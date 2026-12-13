//! What a sequence of a model's verification did, and the steps of a
//! story that do it again.

use crate::block::{Name, StreamRef};
use crate::dynamic::Val;
use crate::runtime::{Inner, Moment};
use crate::story::{ScriptStep, Sending};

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
    trace.iter().flat_map(Did::as_steps).collect()
}

pub(super) fn length(trace: &[Did]) -> usize {
    trace.iter().filter(|did| !matches!(did, Did::Provided(_) | Did::Committed { .. })).count()
}

/// Keep in `trace` the events committed since it last read the run's commits, as a story's
/// `then` reads them: each stream's together, as they stand on it, the streams in the order they
/// committed them. One a rewrite or a compaction erased before the trace kept it is not shown: the
/// story replays to what stayed.
pub(super) fn record_commits(inner: &Inner, trace: &mut Vec<Did>) {
    let read = (trace.iter().rev())
        .find_map(
            |did| if let Did::Committed { through, .. } = did { Some(*through) } else { None },
        )
        .unwrap_or(0);
    let mut committed: Vec<(usize, Vec<Val>)> = Vec::new();
    for &(at, seq) in &inner.commits[read..] {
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
    let through = inner.commits.len();
    trace.extend(committed.into_iter().map(|(at, events)| Did::Committed {
        stream: inner.streams[at].source.clone(),
        events,
        through,
    }));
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
    /// Events committed on one stream since the step before, in order, and how many of the run's
    /// commits the trace has read with them.
    Committed {
        stream: StreamRef,
        events: Vec<Val>,
        through: usize,
    },
}

impl Did {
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
