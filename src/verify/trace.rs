//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::Timestamp;
use crate::block::{Name, StreamRef};
use crate::dynamic::Val;
use crate::model::ModelDef;
use crate::runtime::{Inner, Runtime, TaskKey, Unbuilt, Wiring, new_runtime};
use crate::story::{START, ScriptStep, Sending};
use std::cell::RefMut;
use std::rc::Rc;

use super::BuiltinRule;

/// What every model keeps, broken by a sequence: the search stops there.
pub(super) struct Stopped {
    pub(super) rule: BuiltinRule,
    pub(super) detail: String,
    pub(super) steps: Vec<ScriptStep>,
    /// How many commands the sequence sent.
    pub(super) commands: usize,
}

impl Stopped {
    pub(super) fn new(rule: BuiltinRule, detail: impl Into<String>, trace: &[Did]) -> Stopped {
        Stopped { rule, detail: detail.into(), steps: steps(trace), commands: commands(trace) }
    }
}

pub(super) fn commands(trace: &[Did]) -> usize {
    (trace.iter()).filter(|did| matches!(did, Did::Sent { .. } | Did::DiedSending { .. })).count()
}

/// The steps of a story that do what a sequence did, each step followed by
/// the events it committed (upstream's `Story.then` of each instance).
pub(super) fn steps(trace: &[Did]) -> Vec<ScriptStep> {
    shown(trace).flat_map(Did::as_steps).collect()
}

pub(super) fn length(trace: &[Did]) -> usize {
    shown(trace)
        .filter(|did| !matches!(did, Did::Provided(_) | Did::Committed(_) | Did::Given { .. }))
        .count()
}

/// What of a sequence its story shows: what policies did handling their events again only when
/// one of them changed the model by it (upstream's `resent`, ModelSearch.ts).
fn shown(trace: &[Did]) -> impl Iterator<Item = &Did> {
    let resent = trace.iter().any(|did| matches!(did, Did::Redelivered { changed: true, .. }));
    trace.iter().filter(move |did| resent || !did.again())
}

/// A sequence's runtime, made fresh with how far its trace has read its commit log: the one
/// way a trace is told what was committed, each commit once.
pub(super) struct Traced {
    rt: Runtime,
    read: usize,
}

impl Traced {
    pub(super) fn new(model: Rc<ModelDef>, wiring: Rc<Wiring>) -> Result<Traced, Unbuilt> {
        Ok(Traced { rt: new_runtime(model, wiring, START)?, read: 0 })
    }

    pub(super) fn runtime(&self) -> &Runtime {
        &self.rt
    }

    pub(super) fn advance_read(&mut self) {
        self.read = self.rt.state().commits.len();
    }

    /// Borrow the runtime state mutably once, recording any unread commits into `trace`,
    /// and return the borrow alongside the current clock time for rule inspection.
    pub(super) fn record_and_state_mut(
        &mut self,
        trace: &mut Vec<Did>,
    ) -> (RefMut<'_, Inner>, Timestamp) {
        let inner = self.rt.state_mut();
        record_commits_from(&mut self.read, &inner, trace);
        (inner, self.rt.now())
    }
}

/// Keep in `trace` the events committed since it last read the log, as a story's `then`
/// reads them: each stream's together, as they stand on it, the streams in the order they
/// committed them. One a rewrite or a compaction erased before the trace kept it is not
/// shown: the story replays to what stayed.
fn record_commits_from(read: &mut usize, inner: &Inner, trace: &mut Vec<Did>) {
    let unread = std::mem::replace(read, inner.commits.len());
    let pending = &inner.commits[unread..];
    if pending.is_empty() {
        return;
    }
    if let &[(at, seq)] = pending {
        let stream = &inner.streams[at];
        if let Ok(stayed) = stream.events.binary_search_by_key(&seq, |recorded| recorded.seq) {
            trace.push(Did::Committed(Committed {
                stream: stream.source.clone(),
                events: vec![stream.events[stayed].event.clone()],
            }));
        }
        return;
    }
    let mut committed: Vec<(usize, Vec<Val>)> = Vec::new();
    for &(at, seq) in pending {
        let events = &inner.streams[at].events;
        let Ok(stayed) = events.binary_search_by_key(&seq, |recorded| recorded.seq) else {
            continue;
        };
        let event = events[stayed].event.clone();
        match committed.iter_mut().find(|(stream, _)| *stream == at) {
            Some((_, stream_events)) => stream_events.push(event),
            None => committed.push((at, vec![event])),
        }
    }
    trace.extend(committed.into_iter().map(|(at, events)| {
        Did::Committed(Committed { stream: inner.streams[at].source.clone(), events })
    }));
}

/// Events committed on one stream since the step before, in order: only [`Traced`] makes one.
#[derive(Clone)]
pub(super) struct Committed {
    stream: StreamRef,
    events: Vec<Val>,
}

/// Whether a command sent in a sequence was accepted or rejected.
#[derive(Clone)]
pub(super) enum SendOutcome {
    Accepted,
    Rejected(Val),
}

/// Whether a stubbed external call happened on the initial delivery or on a redelivery.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Delivery {
    Initial,
    Redelivered,
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
#[derive(Clone)]
pub(super) enum Did {
    /// A service every command is sent with, as its `Debug` shows it.
    Provided(String),
    Given {
        stream: StreamRef,
        events: Vec<Val>,
    },
    /// A command, and whether it was accepted or rejected.
    Sent {
        sending: Sending,
        outcome: SendOutcome,
    },
    /// A call to a stubbed operation, and the answer it was given.
    Answered {
        operation: Name,
        args: Val,
        answer: Result<Val, Val>,
        delivery: Delivery,
    },
    /// A policy's task handling its event a second time ran, and whether it wrote events.
    Redelivered {
        policy: Name,
        task: TaskKey,
        changed: bool,
    },
    Clock(Timestamp),
    /// The model's code panicked while sending a command.
    DiedSending {
        sending: Sending,
        defect: String,
    },
    /// The model's code panicked outside sending a command.
    Died {
        defect: String,
    },
    Committed(Committed),
}

impl Did {
    /// Whether a policy handling its event again did it.
    fn again(&self) -> bool {
        matches!(
            self,
            Did::Redelivered { .. } | Did::Answered { delivery: Delivery::Redelivered, .. }
        )
    }

    fn as_steps(&self) -> Vec<ScriptStep> {
        let shown = |value: &Val| value.code().to_string();
        match self {
            Did::Provided(service) => vec![ScriptStep::Provide(service.clone())],
            Did::Given { stream, events } => vec![ScriptStep::Given {
                aggregate: stream.name().to_string(),
                target: stream.key().to_string(),
                events: events.iter().map(shown).collect(),
            }],
            Did::Sent { sending, outcome: SendOutcome::Accepted } => {
                vec![ScriptStep::When(shown(&sending.command))]
            }
            Did::Sent { sending, outcome: SendOutcome::Rejected(rejection) } => {
                vec![ScriptStep::Rejected {
                    command: shown(&sending.command),
                    rejection: shown(rejection),
                }]
            }
            Did::Redelivered { policy, .. } => vec![ScriptStep::Redelivered(policy.to_string())],
            Did::Answered { operation, args, answer, .. } => vec![
                ScriptStep::Call { operation: operation.to_string(), args: shown(args) },
                match answer {
                    Ok(output) => ScriptStep::Succeed {
                        operation: operation.to_string(),
                        output: shown(output),
                    },
                    Err(error) => {
                        ScriptStep::Fail { operation: operation.to_string(), error: shown(error) }
                    }
                },
            ],
            Did::Clock(at) => vec![ScriptStep::Clock(*at)],
            Did::DiedSending { sending, defect } => vec![ScriptStep::Died {
                command: Some(shown(&sending.command)),
                defect: defect.clone(),
            }],
            Did::Died { defect } => {
                vec![ScriptStep::Died { command: None, defect: defect.clone() }]
            }
            Did::Committed(Committed { stream, events }) => vec![ScriptStep::Then {
                aggregate: stream.name().to_string(),
                target: stream.key().to_string(),
                events: events.iter().map(shown).collect(),
            }],
        }
    }
}
