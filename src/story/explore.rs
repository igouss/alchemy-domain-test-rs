use crate::block::StreamRef;
use crate::runtime::{
    self, AccessSet, Accesses, Ready, Runtime, RuntimeFailure, Scheduler, Unbuilt, Unit,
    new_runtime,
};
use std::collections::VecDeque;

use super::{Config, Halt, MAX_ORDERS, START, Step, StepFailed, StoryFailure, report, run_steps};

#[derive(Clone, Copy, PartialEq, Eq)]
enum BranchState {
    Untried,
    Queued,
    Done,
}

struct Choice {
    ready: Vec<(Ready, BranchState)>,
    chosen: usize,
    /// Indexes into `ready` still to try first here.
    todo: VecDeque<usize>,
}

struct Explorer {
    path: Vec<Choice>,
    depth: usize,
    accessed: Accesses,
}

impl Scheduler for Explorer {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        let same = |known: &Choice| {
            known.ready.len() == ready.len()
                && known.ready.iter().zip(ready).all(|((a, _), b)| a.unit == b.unit)
        };
        let index = if let Some(known) = self.path.get(self.depth).filter(|known| same(known)) {
            known.chosen
        } else {
            // A different queue than the replayed prefix had: start a fresh choice here.
            let index = self
                .path
                .get(self.depth)
                .and_then(|known| {
                    let chosen = &known.ready[known.chosen].0.unit;
                    ready.iter().position(|r| r.unit == *chosen)
                })
                .unwrap_or(0);
            self.path.truncate(self.depth);
            let entries = ready
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let state = if i == index { BranchState::Done } else { BranchState::Untried };
                    (r.clone(), state)
                })
                .collect();
            self.path.push(Choice { ready: entries, chosen: index, todo: VecDeque::new() });
            index
        };
        self.depth += 1;
        index
    }

    fn ran(&mut self, ran: &Unit, access: AccessSet) {
        self.accessed.ran(ran, access);
    }

    fn tracks_access(&self) -> bool {
        true
    }
}

enum NextOrder {
    Continue,
    Done,
    TooMany,
}

struct Exploration {
    path: Vec<Choice>,
    order: usize,
}

impl Exploration {
    fn new() -> Self {
        Self { path: Vec::new(), order: 1 }
    }

    fn swaps(&self) -> Vec<String> {
        self.path
            .iter()
            .filter(|c| c.chosen != 0)
            .map(|c| format!("{} ran before {}", c.ready[c.chosen].0.label, c.ready[0].0.label))
            .collect()
    }

    /// Record any ready unit that conflicted with what ran ahead of it, then pick the deepest
    /// queued alternative to explore next.
    fn advance(&mut self, accessed: &Accesses) -> NextOrder {
        for choice in &mut self.path {
            let chosen = choice.chosen;
            for i in 0..choice.ready.len() {
                if choice.ready[i].1 == BranchState::Untried
                    && accessed.conflict(&choice.ready[chosen].0.unit, &choice.ready[i].0.unit)
                {
                    choice.ready[i].1 = BranchState::Queued;
                    choice.todo.push_back(i);
                }
            }
        }
        while let Some(choice) = self.path.last_mut() {
            if let Some(next) = choice.todo.pop_front() {
                if self.order >= MAX_ORDERS {
                    return NextOrder::TooMany;
                }
                self.order += 1;
                choice.ready[next].1 = BranchState::Done;
                choice.chosen = next;
                return NextOrder::Continue;
            }
            self.path.pop();
        }
        NextOrder::Done
    }
}

/// Run a story once per order of its concurrent work that can matter: when
/// several units (policy deliveries, saga steps, scheduled commands) are ready
/// at once, a unit is also tried first when it conflicts with one let ahead of
/// it: one writes what the other reads or writes (src/runtime/access.rs).
/// Units that do not conflict commute, so one order covers them. Depth first,
/// replaying the story from a fresh runtime each time. Every run must pass.
pub(super) async fn explore(config: &Config, steps: &[Step]) -> Result<(), Halt> {
    let mut exploration = Exploration::new();
    loop {
        let mut explorer = Explorer {
            path: std::mem::take(&mut exploration.path),
            depth: 0,
            accessed: Accesses::default(),
        };
        let result = run_once(config, steps, &mut explorer).await;
        let Explorer { mut path, depth, accessed } = explorer;
        path.truncate(depth);
        exploration.path = path;
        if let Err(halt) = result {
            let Halt::Failed(failure) = halt else {
                return Err(halt);
            };
            let swaps = exploration.swaps();
            return Err(Halt::Failed(if swaps.is_empty() {
                failure
            } else {
                failure.in_order(swaps)
            }));
        }
        match exploration.advance(&accessed) {
            NextOrder::Continue => {}
            NextOrder::Done => return Ok(()),
            NextOrder::TooMany => {
                let failed = StepFailed::at_end(format!(
                    "the story has more than {MAX_ORDERS} orders of concurrent work that commit to the same streams; split it into smaller stories"
                ));
                return Err(Halt::Failed(StoryFailure::of_steps(failed, steps, &*config.dialect)));
            }
        }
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
    StepFailed::at_step(step, failure.to_string())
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
    let release_fault = rt.setup.handlers.resources.borrow_mut().release().err();
    // A fault halted the run where it stood: it, not the step it stopped, is the outcome.
    if let Some(fault) = rt.take_fault().or(release_fault) {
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
