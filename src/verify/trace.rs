//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::block::{Name, StreamRef};
use crate::dynamic::Val;
use crate::runtime::{Inner, Moment};
use crate::story::{ScriptStep, Sending};
use std::collections::HashMap;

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
    /// What every model keeps, of `kind`, broken by the sequence that did `trace`.
    pub(super) fn new(kind: RuleKind, detail: impl Into<String>, trace: &[Did]) -> Stopped {
        Stopped { kind, detail: detail.into(), steps: steps(trace), commands: commands(trace) }
    }
}

/// How many commands a sequence that did `trace` sent.
pub(super) fn commands(trace: &[Did]) -> usize {
    (trace.iter())
        .filter(|did| matches!(did, Did::Sent(..) | Did::Died { sending: Some(_), .. }))
        .count()
}

/// The steps of a story that do what a sequence did, each step followed by
/// the events it committed (upstream's `Story.then` of each instance).
pub(super) fn steps(trace: &[Did]) -> Vec<ScriptStep> {
    trace.iter().flat_map(Did::as_steps).collect()
}

/// How long a sequence is: what it did, not what it was given or what committed.
pub(super) fn length(trace: &[Did]) -> usize {
    trace.iter().filter(|did| !matches!(did, Did::Provided(_) | Did::Committed { .. })).count()
}

/// Keep in `trace` the events committed since those it holds, as a story's
/// `then` reads them: each stream's events past the last one the trace holds,
/// together, the streams in the order they committed them. An event a
/// rewrite removed before it was kept is not there to keep.
pub(super) fn record_commits(inner: &Inner, trace: &mut Vec<Did>) {
    let mut kept: HashMap<StreamRef, u64> = HashMap::new();
    for did in trace.iter() {
        if let Did::Committed { stream, last, .. } = did {
            kept.insert(stream.clone(), *last);
        }
    }
    let past = |at: usize| kept.get(&inner.streams[at].source).copied().unwrap_or(0);
    let mut streams: Vec<usize> = Vec::new();
    for &(at, seq) in &inner.commits {
        if seq > past(at) && !streams.contains(&at) {
            streams.push(at);
        }
    }
    let committed: Vec<Did> = (streams.into_iter())
        .filter_map(|at| {
            let instance = &inner.streams[at];
            let new: Vec<_> =
                (instance.events.iter()).filter(|recorded| recorded.seq > past(at)).collect();
            let last = new.last()?.seq;
            Some(Did::Committed {
                stream: instance.source.clone(),
                events: new.into_iter().map(|recorded| recorded.event.clone()).collect(),
                last,
            })
        })
        .collect();
    trace.extend(committed);
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
#[derive(Clone)]
pub(super) enum Did {
    /// A service every command is sent with, as its `Debug` shows it.
    Provided(String),
    /// A command, and the rejection it was refused with, if it was.
    Sent(Sending, Option<Val>),
    /// A call to a stubbed operation, and the answer it was given.
    Answered {
        operation: Name,
        args: Val,
        answer: Result<Val, Val>,
    },
    Clock(Moment),
    /// The model's code panicked: while the command was being sent, if one was.
    Died {
        sending: Option<Sending>,
        defect: String,
    },
    /// Events committed on one stream since the step before, in order, and
    /// the number of the last of them there.
    Committed {
        stream: StreamRef,
        events: Vec<Val>,
        last: u64,
    },
}

impl Did {
    /// The steps of a story that do the same.
    fn as_steps(&self) -> Vec<ScriptStep> {
        let shown = |value: &dyn std::fmt::Debug| format!("{value:?}");
        match self {
            Did::Provided(service) => vec![ScriptStep::Provide(service.clone())],
            Did::Sent(command, None) => vec![ScriptStep::When(shown(command))],
            Did::Sent(command, Some(rejection)) => {
                vec![ScriptStep::Rejected { command: shown(command), rejection: shown(rejection) }]
            }
            Did::Answered { operation, args, answer } => vec![
                ScriptStep::Call { operation: operation.to_string(), args: shown(args) },
                ScriptStep::Answer {
                    operation: operation.to_string(),
                    answer: answer.as_ref().map(|value| shown(value)).map_err(|error| shown(error)),
                },
            ],
            Did::Clock(at) => vec![ScriptStep::Clock((*at).into())],
            Did::Died { sending, defect } => vec![ScriptStep::Died {
                command: sending.as_ref().map(|command| shown(command)),
                defect: defect.clone(),
            }],
            Did::Committed { stream, events, .. } => vec![ScriptStep::Then {
                aggregate: stream.name().to_string(),
                target: stream.key().to_string(),
                events: events.iter().map(|event| shown(event)).collect(),
            }],
        }
    }
}
