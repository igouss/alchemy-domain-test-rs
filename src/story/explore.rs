use crate::runtime::{Scheduler, Shared, drive, new_runtime};
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::poll_fn;
use std::rc::Rc;

use super::{
    Config, MAX_ORDERS, START, Step, StepFailed, StepReport, StepStatus, StoryFailure, report,
    run_steps,
};

/// A choice the runtime asked for: the writers that were ready, and the one that ran.
pub(super) struct Choice {
    pub(super) ready: Vec<String>,
    pub(super) chosen: String,
    /// Writers already tried first here, and those still to try.
    pub(super) done: Vec<String>,
    pub(super) todo: Vec<String>,
}

pub(super) struct Explorer {
    pub(super) path: Vec<Choice>,
    pub(super) depth: usize,
    pub(super) wrote: HashMap<String, Vec<String>>,
}

impl Scheduler for Explorer {
    fn choose(&mut self, ready: &[String]) -> usize {
        let known = self.path.get(self.depth);
        let index = known
            .and_then(|known| ready.iter().position(|label| *label == known.chosen))
            .unwrap_or(0);
        if known.is_none_or(|known| known.ready != ready) {
            // A different queue than the replayed prefix had: start a fresh choice here.
            self.path.truncate(self.depth);
            self.path.push(Choice {
                ready: ready.to_vec(),
                chosen: ready[index].clone(),
                done: vec![ready[index].clone()],
                todo: Vec::new(),
            });
        }
        self.depth += 1;
        index
    }

    fn ran(&mut self, label: &str, touched: &[String]) {
        let wrote = self.wrote.entry(label.to_string()).or_default();
        for stream in touched {
            if !wrote.contains(stream) {
                wrote.push(stream.clone());
            }
        }
    }
}

/// Run a story once per order of its concurrent work that can matter: when
/// several writers (policy deliveries, saga runs and the commands they send)
/// are ready at once, a writer is also tried first when it touched a stream
/// that a writer let ahead of it also touched. Writers on different streams
/// commute, so one order covers them. Depth first, replaying the story from a
/// fresh runtime each time. Every run must pass.
pub(super) async fn explore(config: &Config, steps: &[Step]) -> Result<(), StoryFailure> {
    let mut path: Vec<Choice> = Vec::new();
    let mut order = 1;
    loop {
        let explorer = RefCell::new(Explorer {
            path,
            depth: 0,
            wrote: HashMap::new(),
        });
        let result = run_once(config, steps, &explorer).await;
        let Explorer {
            path: ran,
            depth,
            wrote,
        } = explorer.into_inner();
        path = ran;
        path.truncate(depth);
        if let Err(failure) = result {
            let swaps: Vec<String> = path
                .iter()
                .filter(|c| c.chosen != c.ready[0])
                .map(|c| format!("{} ran before {}", c.chosen, c.ready[0]))
                .collect();
            if swaps.is_empty() {
                return Err(failure);
            }
            let head = format!("in another order of concurrent work: {}", swaps.join("; "));
            return Err(StoryFailure {
                message: format!(
                    "{}\n  {head}{}",
                    failure.reason,
                    &failure.message[failure.reason.len()..]
                ),
                reason: format!("{}\n  {head}", failure.reason),
                order: swaps,
                ..failure
            });
        }
        // A writer let wait behind one that touched the same stream is tried first there.
        let conflicts = |a: &str, b: &str| {
            let left = wrote.get(a).map_or(&[][..], Vec::as_slice);
            wrote
                .get(b)
                .is_some_and(|right| right.iter().any(|stream| left.contains(stream)))
        };
        for choice in &mut path {
            for other in &choice.ready {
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
            return Err(StoryFailure {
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
                        summary: step.describe(),
                    })
                    .collect(),
                events: Vec::new(),
                order: Vec::new(),
            });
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
    poll_fn(|cx| drive(rt, scheduler, cx))
        .await
        .map_err(|message| StepFailed {
            step,
            message,
            ..Default::default()
        })
}

pub(super) async fn run_once(
    config: &Config,
    steps: &[Step],
    scheduler: &RefCell<dyn Scheduler + '_>,
) -> Result<(), StoryFailure> {
    let rt = new_runtime(
        config.model.0.clone(),
        Rc::new(config.wiring.clone()),
        START,
    );
    // The aggregates the story touched, for the report's "events so far".
    let mut touched: Vec<String> = Vec::new();
    let result = run_steps(&rt, config, steps, scheduler, &mut touched).await;
    result.map_err(|failure| report(failure, steps, &rt.borrow(), &touched))
}
