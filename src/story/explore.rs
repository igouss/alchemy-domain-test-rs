use crate::dynamic::StreamRef;
use crate::runtime::{self, Access, Ready, Scheduler, Shared, Unbuilt, Unit, new_runtime};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::{
    Config, Failure, Halt, MAX_ORDERS, START, Step, StepFailed, StepReport, StepStatus,
    StoryFailure, report, run_steps,
};

/// A choice the runtime asked for: the units that were ready, and the one that ran.
pub(super) struct Choice {
    pub(super) ready: Vec<Ready>,
    pub(super) chosen: Unit,
    /// Units already tried first here, and those still to try.
    pub(super) done: Vec<Unit>,
    pub(super) todo: Vec<Unit>,
}

impl Choice {
    /// How a report shows a unit that was ready here.
    fn label(&self, unit: &Unit) -> &str {
        self.ready
            .iter()
            .find(|ready| ready.unit == *unit)
            .map_or("", |ready| ready.label.as_str())
    }
}

pub(super) struct Explorer {
    pub(super) path: Vec<Choice>,
    pub(super) depth: usize,
    /// What each unit read and wrote in this run.
    pub(super) accessed: HashMap<Unit, Access>,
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
                todo: Vec::new(),
            });
        }
        self.depth += 1;
        index
    }

    fn ran(&mut self, ran: &Ready, access: Access) {
        self.accessed
            .entry(ran.unit.clone())
            .or_default()
            .join(access);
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
        let explorer = RefCell::new(Explorer {
            path,
            depth: 0,
            accessed: HashMap::new(),
        });
        let result = run_once(config, steps, &explorer).await;
        let Explorer {
            path: ran,
            depth,
            accessed,
        } = explorer.into_inner();
        path = ran;
        path.truncate(depth);
        if let Err(halt) = result {
            let Halt::Failed(failure) = halt else {
                return Err(halt);
            };
            let swaps: Vec<String> = path
                .iter()
                .filter(|c| c.chosen != c.ready[0].unit)
                .map(|c| format!("{} ran before {}", c.label(&c.chosen), c.ready[0].label))
                .collect();
            if swaps.is_empty() {
                return Err(Halt::Failed(failure));
            }
            let head = format!("in another order of concurrent work: {}", swaps.join("; "));
            let mut failure = failure;
            let failed = &mut *failure.0;
            failed.message = format!(
                "{}\n  {head}{}",
                failed.reason,
                &failed.message[failed.reason.len()..]
            );
            failed.reason = format!("{}\n  {head}", failed.reason);
            failed.order = swaps;
            return Err(Halt::Failed(failure));
        }
        // A unit let wait behind one it conflicts with is tried first there.
        let conflicts = |a: &Unit, b: &Unit| {
            accessed
                .get(a)
                .zip(accessed.get(b))
                .is_some_and(|(a, b)| a.conflicts(b))
        };
        for choice in &mut path {
            for other in &choice.ready {
                let other = &other.unit;
                if !choice.done.contains(other)
                    && !choice.todo.contains(other)
                    && conflicts(&choice.chosen, other)
                {
                    choice.todo.push(other.clone());
                }
            }
        }
        let Some(last) = path.iter().rposition(|choice| !choice.todo.is_empty()) else {
            return Ok(());
        };
        if order >= MAX_ORDERS {
            let reason = format!(
                "the story has more than {MAX_ORDERS} orders of concurrent work that commit to the same streams; split it into smaller stories"
            );
            return Err(Halt::Failed(StoryFailure(Box::new(Failure {
                step: steps.len(),
                message: reason.clone(),
                reason,
                steps: steps
                    .iter()
                    .enumerate()
                    .map(|(index, step)| StepReport {
                        step: index + 1,
                        kind: step.kind(),
                        status: StepStatus::Passed,
                        summary: step.describe(&*config.dialect),
                    })
                    .collect(),
                events: Vec::new(),
                order: Vec::new(),
            }))));
        }
        order += 1;
        path.truncate(last + 1);
        let choice = &mut path[last];
        let next = choice.todo.remove(0);
        choice.done.push(next.clone());
        choice.chosen = next;
    }
}

pub(super) async fn settle(
    rt: &Shared,
    scheduler: &RefCell<dyn Scheduler + '_>,
    step: usize,
) -> Result<(), StepFailed> {
    runtime::settle(rt, scheduler)
        .await
        .map_err(|failure| StepFailed {
            step,
            message: failure.to_string(),
            ..Default::default()
        })
}

pub(super) async fn run_once(
    config: &Config,
    steps: &[Step],
    scheduler: &RefCell<dyn Scheduler + '_>,
) -> Result<(), Halt> {
    let rt = new_runtime(
        config.model.0.clone(),
        Rc::new(config.wiring.clone()),
        config.instruments.clone(),
        START,
    )
    .map_err(|unbuilt| match unbuilt {
        Unbuilt::Faulted(fault) => Halt::Faulted(fault),
        Unbuilt::Refused(error) => Halt::Refused(error),
    })?;
    // The aggregates the story touched, for the report's "events so far".
    let mut touched: Vec<StreamRef> = Vec::new();
    let result = run_steps(&rt, config, steps, scheduler, &mut touched).await;
    // The run has ended: what its handlers hold is released, and a fault
    // doing it halts the run as any host callback's does.
    let handlers = rt.borrow().handlers.clone();
    if let Err(fault) = handlers.resources.release() {
        rt.borrow_mut().fault(fault);
    }
    // A fault halted the run where it stood: it, not the step it stopped, is the outcome.
    if let Some(fault) = rt.borrow_mut().fault.take() {
        return Err(Halt::Faulted(fault));
    }
    result.map_err(|failure| {
        Halt::Failed(report(
            failure,
            steps,
            &rt.borrow(),
            &touched,
            &*config.dialect,
        ))
    })
}
