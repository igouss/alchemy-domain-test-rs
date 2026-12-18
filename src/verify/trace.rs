//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::Timestamp;
use crate::block::{Name, StreamRef};
use crate::dynamic::Val;
use crate::model::ModelDef;
use crate::runtime::{Runtime, TaskKey, Unbuilt, Wiring, new_runtime};
use crate::story::{START, ScriptStep, Sending};
use std::cell::Cell;
use std::rc::Rc;

use super::RuleKind;

/// What every model keeps, broken by a sequence: the search stops there.
pub(super) struct Stopped {
    pub(super) kind: RuleKind,
    pub(super) detail: String,
    pub(super) steps: Vec<ScriptStep>,
    /// How many commands the sequence sent.
    pub(super) commands: usize,
}

impl Stopped {
    pub(super) fn new(kind: RuleKind, detail: impl Into<String>, trace: &[Did]) -> Stopped {
        Stopped { kind, detail: detail.into(), steps: steps(trace), commands: commands(trace) }
    }
}

pub(super) fn commands(trace: &[Did]) -> usize {
    (trace.iter())
        .filter(|did| matches!(did, Did::Sent(..) | Did::Died { sending: Some(_), .. }))
        .count()
}

/// The steps of a story that do what a sequence did, each step followed by
/// the events it committed (upstream's `Story.then` of each instance).
pub(super) fn steps(trace: &[Did]) -> Vec<ScriptStep> {
    shown(trace).flat_map(Did::as_steps).collect()
}

pub(super) fn length(trace: &[Did]) -> usize {
    shown(trace).filter(|did| !matches!(did, Did::Provided(_) | Did::Committed(_))).count()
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
    read: Cell<usize>,
}

impl Traced {
    pub(super) fn new(model: Rc<ModelDef>, wiring: Rc<Wiring>) -> Result<Traced, Unbuilt> {
        Ok(Traced { rt: new_runtime(model, wiring, START)?, read: Cell::new(0) })
    }

    pub(super) fn runtime(&self) -> &Runtime {
        &self.rt
    }

    /// Keep in `trace` the events committed since it last read the log, as a story's `then`
    /// reads them: each stream's together, as they stand on it, the streams in the order they
    /// committed them. One a rewrite or a compaction erased before the trace kept it is not
    /// shown: the story replays to what stayed.
    pub(super) fn record_commits(&self, trace: &mut Vec<Did>) {
        let inner = self.rt.state();
        let unread = self.read.replace(inner.commits.len());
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
}

/// Events committed on one stream since the step before, in order: only [`Traced`] makes one.
#[derive(Clone)]
pub(super) struct Committed {
    stream: StreamRef,
    events: Vec<Val>,
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
#[derive(Clone)]
pub(super) enum Did {
    /// A service every command is sent with, as its `Debug` shows it.
    Provided(String),
    /// A command, and the rejection it was refused with, if it was.
    Sent(Sending, Option<Val>),
    /// A call to a stubbed operation, and the answer it was given: by a policy handling its
    /// event again, or not.
    Answered {
        operation: Name,
        args: Val,
        answer: Result<Val, Val>,
        again: bool,
    },
    /// A policy's task handling its event a second time ran, and whether it wrote events.
    Redelivered {
        policy: Name,
        task: TaskKey,
        changed: bool,
    },
    Clock(Timestamp),
    /// The model's code panicked: while the command was being sent, if one was.
    Died {
        sending: Option<Sending>,
        defect: String,
    },
    Committed(Committed),
}

impl Did {
    /// Whether a policy handling its event again did it.
    fn again(&self) -> bool {
        matches!(self, Did::Redelivered { .. } | Did::Answered { again: true, .. })
    }

    fn as_steps(&self) -> Vec<ScriptStep> {
        let shown = |value: &Val| value.code().to_string();
        match self {
            Did::Provided(service) => vec![ScriptStep::Provide(service.clone())],
            Did::Sent(sending, None) => vec![ScriptStep::When(shown(&sending.command))],
            Did::Sent(sending, Some(rejection)) => vec![ScriptStep::Rejected {
                command: shown(&sending.command),
                rejection: shown(rejection),
            }],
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
            Did::Died { sending, defect } => vec![ScriptStep::Died {
                command: sending.as_ref().map(|sending| shown(&sending.command)),
                defect: defect.clone(),
            }],
            Did::Committed(Committed { stream, events }) => vec![ScriptStep::Then {
                aggregate: stream.name().to_string(),
                target: stream.key().to_string(),
                events: events.iter().map(shown).collect(),
            }],
        }
    }
}
