use crate::block::StreamRef;
use crate::runtime::{
    self, Access, Accesses, Ready, Runtime, RuntimeFailure, Scheduler, Unbuilt, Unit, new_runtime,
};
use std::collections::VecDeque;

use super::{
    Config, FailedAt, Halt, MAX_ORDERS, START, Step, StepFailed, StoryFailure, report, run_steps,
    story_reports,
};

pub(super) struct Choice {
    pub(super) ready: Vec<Ready>,
    pub(super) chosen: Unit,
    /// Units already tried first here, and those still to try.
    pub(super) done: Vec<Unit>,
    pub(super) todo: VecDeque<Unit>,
}

impl Choice {
    fn label(&self, unit: &Unit) -> Option<&crate::runtime::TaskLabel> {
        self.ready.iter().find(|ready| ready.unit == *unit).map(|ready| &ready.label)
    }
}

pub(super) struct Explorer {
    pub(super) path: Vec<Choice>,
    pub(super) depth: usize,
    pub(super) accessed: Accesses,
}

impl Scheduler for Explorer {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        let known = self.path.get(self.depth);
        let index = known
            .and_then(|known| ready.iter().position(|ready| ready.unit == known.chosen))
            .unwrap_or(0);
        let same = |known: &Choice| {
            known.ready.len() == ready.len()
                && known.ready.iter().zip(ready).all(|(a, b)| a.unit == b.unit)
        };
        if known.is_none_or(|known| !same(known)) {
            // A different queue than the replayed prefix had: start a fresh choice here.
            self.path.truncate(self.depth);
            self.path.push(Choice {
                ready: ready.to_vec(),
                chosen: ready[index].unit.clone(),
                done: vec![ready[index].unit.clone()],
                todo: VecDeque::new(),
            });
        }
        self.depth += 1;
        index
    }

    fn ran(&mut self, ran: &Unit, access: Access) {
        self.accessed.ran(ran, access);
    }

    fn tracks_access(&self) -> bool {
        true
    }
}

/// Run a story once per order of its concurrent work that can matter: when
/// several units (policy deliveries, saga steps, scheduled commands) are ready
/// at once, a unit is also tried first when it conflicts with one let ahead of
/// it: one writes what the other reads or writes (src/runtime/access.rs).
/// Units that do not conflict commute, so one order covers them. Depth first,
/// replaying the story from a fresh runtime each time. Every run must pass.
pub(super) async fn explore(config: &Config, steps: &[Step]) -> Result<(), Halt> {
    let mut path: Vec<Choice> = Vec::new();
    let mut order = 1;
    loop {
        let mut explorer = Explorer { path, depth: 0, accessed: Accesses::default() };
        let result = run_once(config, steps, &mut explorer).await;
        let Explorer { path: ran, depth, accessed } = explorer;
        path = ran;
        path.truncate(depth);
        if let Err(halt) = result {
            let Halt::Failed(failure) = halt else {
                return Err(halt);
            };
            let swaps: Vec<String> = path
                .iter()
                .filter(|c| c.chosen != c.ready[0].unit)
                .map(|c| match c.label(&c.chosen) {
                    Some(chosen) => format!("{chosen} ran before {}", c.ready[0].label),
                    None => format!(" ran before {}", c.ready[0].label),
                })
                .collect();
            if swaps.is_empty() {
                return Err(Halt::Failed(failure));
            }
            return Err(Halt::Failed(failure.in_order(swaps)));
        }
        // A unit let wait behind one it conflicts with is tried first there.
        for choice in &mut path {
            for other in &choice.ready {
                let other = &other.unit;
                if !choice.done.contains(other)
                    && !choice.todo.contains(other)
                    && accessed.conflict(&choice.chosen, other)
                {
                    choice.todo.push_back(other.clone());
                }
            }
        }
        let Some(last) = path.iter().rposition(|choice| !choice.todo.is_empty()) else {
            return Ok(());
        };
        if order >= MAX_ORDERS {
            let failed = StepFailed {
                at: FailedAt::End,
                message: format!(
                    "the story has more than {MAX_ORDERS} orders of concurrent work that commit to the same streams; split it into smaller stories"
                ),
                ..StepFailed::default()
            };
            let reports = story_reports(&failed, steps, &*config.dialect);
            return Err(Halt::Failed(StoryFailure::of_steps(failed, reports)));
        }
        order += 1;
        path.truncate(last + 1);
        let choice = &mut path[last];
        let Some(next) = choice.todo.pop_front() else {
            return Ok(());
        };
        choice.done.push(next.clone());
        choice.chosen = next;
    }
}

pub(super) async fn settle(
    rt: &Runtime,
    scheduler: &mut dyn Scheduler,
    step: usize,
) -> Result<(), StepFailed> {
    runtime::settle(rt, scheduler).await.map_err(|failure| failed_at(step, &failure))
}

/// Hand every batch the run holds over as the step at `step` ends.
pub(super) fn hand_over(rt: &Runtime, step: usize) -> Result<(), StepFailed> {
    runtime::handed_over(rt).map_err(|failure| failed_at(step, &failure))
}

fn failed_at(step: usize, failure: &RuntimeFailure) -> StepFailed {
    StepFailed { at: FailedAt::Step(step), message: failure.to_string(), ..Default::default() }
}

pub(super) async fn run_once(
    config: &Config,
    steps: &[Step],
    scheduler: &mut dyn Scheduler,
) -> Result<(), Halt> {
    let rt =
        new_runtime(config.model.0.clone(), config.wiring.clone(), START).map_err(|error| {
            match error {
                Unbuilt::Faulted(fault) => Halt::Faulted(fault),
                Unbuilt::Refused(error) => Halt::Refused(error),
            }
        })?;
    let mut touched: Vec<StreamRef> = Vec::new();
    let result = run_steps(&rt, config, steps, scheduler, &mut touched).await;
    // The run has ended: what its handlers hold is released, and a fault
    // doing it halts the run as any host callback's does.
    if let Err(fault) = rt.setup.handlers.resources.borrow().release() {
        rt.state_mut().fault(fault);
    }
    // A fault halted the run where it stood: it, not the step it stopped, is the outcome.
    if let Some(fault) = rt.state_mut().fault.take() {
        return Err(Halt::Faulted(fault));
    }
    result.map_err(|failure| {
        Halt::Failed(report(
            failure,
            steps,
            &rt.setup.model,
            &rt.state(),
            &touched,
            &*config.dialect,
        ))
    })
}
