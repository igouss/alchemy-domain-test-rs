use crate::domain::{Aggregate, Command, Cx, Handles, Receipt, Services};
use crate::model::ModelDef;
use crate::time::Timestamp;
use crate::value::short_type_name;
use std::cell::RefCell;
use std::task::{Context, Poll};

use super::{Death, Note, RunStatus, Shared, TaskKind, TaskState};

/// Picks which ready writer runs next, and learns what each one touched.
pub(crate) trait Scheduler {
    /// Called only when more than one is ready: the index of the one to run.
    fn choose(&mut self, ready: &[String]) -> usize;
    fn ran(&mut self, label: &str, touched: &[String]);
}

/// Runs the first ready writer, in the order they were queued.
pub(crate) struct InOrder;
impl Scheduler for InOrder {
    fn choose(&mut self, _: &[String]) -> usize {
        0
    }
    fn ran(&mut self, _: &str, _: &[String]) {}
}

/// Run one task until it ends, yields its turn, or waits.
pub(super) fn run_unit(rt: &Shared, id: u64, cx: &mut Context<'_>) -> (String, Vec<String>) {
    let (fut, start, label) = {
        let mut inner = rt.borrow_mut();
        inner.note = None;
        inner.current = Some(id);
        inner.touched.clear();
        let task = inner
            .tasks
            .iter_mut()
            .find(|task| task.id == id)
            .expect("a queued task");
        (task.fut.take(), task.start.take(), task.label.clone())
    };
    let mut fut = fut.unwrap_or_else(|| (start.expect("a task not started has its start"))());
    let poll = fut.as_mut().poll(cx);
    let mut dropped = None;
    let touched = {
        let mut inner = rt.borrow_mut();
        inner.current = None;
        let note = inner.note.take();
        let touched = std::mem::take(&mut inner.touched);
        let at = inner
            .tasks
            .iter()
            .position(|task| task.id == id)
            .expect("a queued task");
        match (poll, note) {
            (Poll::Ready(()), _) => {
                inner.tasks.remove(at);
                dropped = Some(fut);
            }
            (Poll::Pending, Some(Note::Yielded(what))) => {
                let ticket = inner.next();
                let task = &mut inner.tasks[at];
                task.fut = Some(fut);
                task.state = TaskState::Ready;
                task.ticket = ticket;
                task.unit += 1;
                task.label = if task.unit > 1 {
                    format!("{} → {what} (step {})", task.base, task.unit)
                } else {
                    format!("{} → {what}", task.base)
                };
            }
            (Poll::Pending, Some(Note::Parked { wake_at, signal })) => {
                let task = &mut inner.tasks[at];
                task.fut = Some(fut);
                task.state = TaskState::Parked;
                task.wake_at = wake_at;
                task.signal = signal;
            }
            (Poll::Pending, Some(Note::Died(defect))) => {
                let task = inner.tasks.remove(at);
                inner.calls.retain(|call| call.how.task != id);
                match task.kind {
                    TaskKind::Saga { name, key } => {
                        inner
                            .sagas
                            .insert((name.clone(), key.clone()), RunStatus::Died(defect.clone()));
                        inner.deaths.push(Death {
                            saga: name,
                            key,
                            defect,
                        });
                    }
                    _ => inner.failures.push(format!("{} died: {defect}", task.base)),
                }
                dropped = Some(fut);
            }
            (Poll::Pending, None) => {
                let task = &mut inner.tasks[at];
                task.fut = Some(fut);
                task.state = TaskState::External;
            }
        }
        touched
    };
    drop(dropped);
    (label, touched)
}

/// Run the model until it settles: every policy, saga and scheduled command
/// that can run has run, and each one left either ended or waits for the story.
pub(crate) fn drive(
    rt: &Shared,
    scheduler: &RefCell<dyn Scheduler + '_>,
    cx: &mut Context<'_>,
) -> Poll<Result<(), String>> {
    for _ in 0..10_000 {
        let ready = {
            let mut inner = rt.borrow_mut();
            inner.fire_due();
            inner.ready()
        };
        if ready.is_empty() {
            // Real calls take real time: wait for them instead of spinning.
            let waiting: Vec<u64> = rt
                .borrow()
                .tasks
                .iter()
                .filter(|task| task.state == TaskState::External)
                .map(|task| task.id)
                .collect();
            if waiting.is_empty() {
                let inner = rt.borrow();
                return Poll::Ready(match inner.failures.first() {
                    Some(failure) => Err(format!("a policy failed: {failure}")),
                    None => Ok(()),
                });
            }
            let mut progressed = false;
            for id in waiting {
                let (label, touched) = run_unit(rt, id, cx);
                scheduler.borrow_mut().ran(&label, &touched);
                progressed |= !rt
                    .borrow()
                    .tasks
                    .iter()
                    .any(|task| task.id == id && task.state == TaskState::External);
            }
            if !progressed {
                return Poll::Pending;
            }
            continue;
        }
        let labels: Vec<String> = ready.iter().map(|(_, label)| label.clone()).collect();
        let choice = if ready.len() > 1 {
            scheduler.borrow_mut().choose(&labels).min(ready.len() - 1)
        } else {
            0
        };
        let (label, touched) = run_unit(rt, ready[choice].0, cx);
        scheduler.borrow_mut().ran(&label, &touched);
    }
    Poll::Ready(Err(
        "the domain did not settle (a policy or a saga is looping?)".to_string(),
    ))
}

/// Why a command could not be decided at all.
pub(crate) fn undefined<C: Command>(model: &ModelDef) -> Option<String> {
    let aggregate = <C::Aggregate as Aggregate>::NAME;
    model.aggregate(aggregate).is_none().then(|| {
        format!(
            "the model {} has no aggregate {aggregate} to decide {}",
            model.name,
            short_type_name::<C>()
        )
    })
}

/// Decide a command on its instance and record what it decided.
pub(crate) fn dispatch<C: Command>(
    rt: &Shared,
    command: &C,
    command_id: &str,
    services: &Services,
) -> Result<Result<Receipt<C::Reply>, C::Rejection>, String> {
    let aggregate = <C::Aggregate as Aggregate>::NAME;
    let id = command.target();
    let (state, now) = {
        let mut inner = rt.borrow_mut();
        if let Some(problem) = undefined::<C>(&inner.model) {
            return Err(problem);
        }
        inner.touch(format!("{aggregate}/{id}"));
        (inner.state_of::<C::Aggregate>(&id), Timestamp(inner.now))
    };
    let events = match <C::Aggregate as Handles<C>>::decide(&state, command, &Cx { now, services })
    {
        Ok(events) => events,
        Err(rejection) => return Ok(Err(rejection)),
    };
    let mut inner = rt.borrow_mut();
    inner.commit::<C::Aggregate>(&id, events, command_id, true);
    let after = inner.state_of::<C::Aggregate>(&id);
    let stream = format!("{aggregate}/{id}");
    let version = inner.stream(&stream).map_or(0, |s| s.len() as u64);
    drop(inner);
    Ok(Ok(Receipt {
        reply: <C::Aggregate as Handles<C>>::reply(&after, command),
        stream,
        version,
    }))
}
