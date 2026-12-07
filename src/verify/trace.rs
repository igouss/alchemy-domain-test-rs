//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::dynamic::{Name, StreamRef, Val};
use crate::runtime::{Inner, Moment};
use crate::story::{ScriptStep, Sending};

use super::{ModelProperty, Stopped};

impl Stopped {
    /// What every model keeps, broken by the sequence that did `trace`.
    pub(super) fn new(
        property: ModelProperty,
        detail: impl Into<String>,
        trace: &[Did],
    ) -> Stopped {
        Stopped { property, detail: detail.into(), story: steps(trace) }
    }
}

/// The steps of a story that do what a sequence did. One that answers a
/// call looks inside the model, so it asserts every event committed, as
/// such a story must.
pub(super) fn steps(trace: &[Did]) -> Vec<ScriptStep> {
    let inside = trace.iter().any(|did| matches!(did, Did::Answered { .. }));
    trace.iter().flat_map(|did| did.as_steps(inside)).collect()
}

/// How long a sequence is: what it did, not what it was given or what committed.
pub(super) fn length(trace: &[Did]) -> usize {
    trace.iter().filter(|did| !matches!(did, Did::Provided(_) | Did::Committed { .. })).count()
}

/// Keep in `trace` the events committed since those it holds, each stream's together.
pub(super) fn record_commits(inner: &Inner, trace: &mut Vec<Did>) {
    let kept: usize = (trace.iter())
        .map(|did| match did {
            Did::Committed { events, .. } => events.len(),
            _ => 0,
        })
        .sum();
    let mut committed: Vec<(usize, Vec<Val>)> = Vec::new();
    for &(at, seq) in inner.commits.iter().skip(kept) {
        let events = &inner.streams[at].events;
        let Ok(found) = events.binary_search_by_key(&seq, |recorded| recorded.seq) else {
            continue;
        };
        let event = events[found].event.clone();
        match committed.iter_mut().find(|(on, _)| *on == at) {
            Some((_, events)) => events.push(event),
            None => committed.push((at, vec![event])),
        }
    }
    trace.extend(
        committed.into_iter().map(|(at, events)| Did::Committed {
            stream: inner.streams[at].source.clone(),
            events,
        }),
    );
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
    /// Events committed on one stream since the step before, in order.
    Committed {
        stream: StreamRef,
        events: Vec<Val>,
    },
}

impl Did {
    /// The steps of a story that do the same, `then`s among them if it looks `inside`.
    fn as_steps(&self, inside: bool) -> Vec<ScriptStep> {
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
            Did::Committed { stream, events } if inside => vec![ScriptStep::Then {
                aggregate: stream.name().to_string(),
                target: stream.key().to_string(),
                events: events.iter().map(|event| shown(event)).collect(),
            }],
            Did::Committed { .. } => Vec::new(),
        }
    }
}
