//! Commands at their decider: an aggregate's instance, or a decision over
//! the instances it reads. Each is decided, then what it recorded commits.

mod aggregate;
mod decision;
mod invariants;
mod meta;
mod traced;

use invariants::BreaksInvariant;
pub(crate) use meta::SendMeta;

use crate::aggregate::{CommandIdReused, Commit};
use crate::definition::NotInModel;
use crate::dynamic::{
    Fault, Key, Name, StreamRef, UndeclaredDecision, UndeclaredEvent, UnreadRecord, Unstorable, Val,
};
use crate::model::Services;
use crate::model::{DecidedBy, ModelDef};
use crate::time::Timestamp;
use crate::vault::{Seal, Unsealed};
use std::fmt;
use std::rc::Rc;

use super::{Cause, Inner, Shared};

/// How a command ended at its decider.
pub(crate) enum Decided {
    /// Its reply, the streams it was decided on, and the events it
    /// recorded, in order.
    Accepted {
        reply: Val,
        commits: Vec<Commit>,
        events: Vec<Val>,
    },
    /// Its rejection.
    Rejected(Val),
}

/// Why a command could not be decided at all: a defect of what sent it.
#[derive(Clone, Debug)]
pub(crate) enum Undecided {
    /// Nothing in the model decides it.
    NotInModel(NotInModel),
    /// Its decision reads an aggregate the model does not have.
    Reads {
        decision: Name,
        aggregate: Name,
        why: NotInModel,
    },
    /// Its decider answered an event or a rejection the command does not
    /// declare: nothing is recorded.
    Undeclared(UndeclaredDecision),
    /// Its decision answered something that is not an event recorded on an
    /// instance it read: nothing is recorded.
    Unread(UnreadRecord),
    /// It recorded an event its aggregate does not store (one it does not
    /// declare, or one that holds a value still plain): nothing is recorded.
    Unstorable(Unstorable),
    /// A host callback's fault, which halts the run.
    Faulted(Fault),
    /// It was not applied: its caller named an id another command was
    /// accepted under (only a caller that names the id meets it).
    Reused(CommandIdReused),
    /// The run enforces invariants, and its events would leave an instance
    /// breaking one: nothing is recorded.
    Breaks(Box<BreaksInvariant>),
}

impl From<NotInModel> for Undecided {
    fn from(why: NotInModel) -> Undecided {
        Undecided::NotInModel(why)
    }
}

impl From<UndeclaredDecision> for Undecided {
    fn from(undeclared: UndeclaredDecision) -> Undecided {
        Undecided::Undeclared(undeclared)
    }
}

impl From<UnreadRecord> for Undecided {
    fn from(unread: UnreadRecord) -> Undecided {
        Undecided::Unread(unread)
    }
}

impl From<Unstorable> for Undecided {
    fn from(unstorable: Unstorable) -> Undecided {
        Undecided::Unstorable(unstorable)
    }
}

impl From<UndeclaredEvent> for Undecided {
    fn from(undeclared: UndeclaredEvent) -> Undecided {
        Undecided::Unstorable(undeclared.into())
    }
}

impl From<Unsealed> for Undecided {
    fn from(unsealed: Unsealed) -> Undecided {
        Undecided::Unstorable(unsealed.into())
    }
}

impl From<BreaksInvariant> for Undecided {
    fn from(breaks: BreaksInvariant) -> Undecided {
        Undecided::Breaks(Box::new(breaks))
    }
}

impl From<Fault> for Undecided {
    fn from(fault: Fault) -> Undecided {
        Undecided::Faulted(fault)
    }
}

/// As a failed step and a died task say it.
impl fmt::Display for Undecided {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Undecided::NotInModel(why) => why.fmt(f),
            Undecided::Reads {
                decision,
                aggregate,
                why,
            } => write!(f, "the decision {decision} reads {aggregate}: {why}"),
            Undecided::Undeclared(undeclared) => undeclared.fmt(f),
            Undecided::Unread(unread) => unread.fmt(f),
            Undecided::Unstorable(unstorable) => unstorable.fmt(f),
            Undecided::Faulted(fault) => write!(f, "a host callback failed: {fault}"),
            Undecided::Reused(reused) => reused.fmt(f),
            Undecided::Breaks(breaks) => breaks.fmt(f),
        }
    }
}

impl Inner {
    /// How the command's decider answered when it was sent before under
    /// its id (upstream's `sendResultOf` and `decisionReceiptOf`): its
    /// first receipt, with its events as they are now (a rewrite since
    /// changed them, or removed some); or `Reused` when its caller named
    /// the id and it is another command than the one first sent under it.
    /// `None`: it was never accepted under the id (a rejection is decided
    /// again).
    ///
    /// `Undecided::Reused` is not a defect of the caller's code but its
    /// answer: the caller named the id, and handles it.
    fn sent_before(
        &mut self,
        model: &ModelDef,
        at: &At,
        meta: &SendMeta,
    ) -> Option<Result<Decided, Undecided>> {
        let id = &meta.command_id;
        match at {
            At::Aggregate {
                aggregate,
                id: instance,
                ..
            } => {
                let stream = StreamRef::aggregate(
                    model.aggregates[*aggregate].name.clone(),
                    instance.as_str(),
                );
                self.access.read(super::Resource::Stream(stream.clone()));
                let found = self.instance(*aggregate, instance)?;
                let stored = found.receipts.get(id)?;
                if let (Some(first), Some(again)) = (&stored.fingerprint, &meta.fingerprint)
                    && first != again
                {
                    return Some(Err(Undecided::Reused(CommandIdReused {
                        command_id: id.clone(),
                    })));
                }
                let from = stored.version - stored.count;
                let events = found
                    .events
                    .iter()
                    .filter(|recorded| recorded.seq > from && recorded.seq <= stored.version)
                    .map(|recorded| recorded.event.clone())
                    .collect();
                Some(Ok(Decided::Accepted {
                    reply: stored.reply.clone(),
                    commits: vec![Commit {
                        stream,
                        version: stored.version,
                    }],
                    events,
                }))
            }
            At::Decision { decision, .. } => {
                let key = (*decision, id.clone());
                let read: Vec<StreamRef> = (self.decided.get(&key)?.commits.iter())
                    .map(|commit| commit.stream.clone())
                    .collect();
                for stream in read {
                    self.access.read(super::Resource::Stream(stream));
                }
                let stored = self.decided.get(&key)?;
                let events = stored
                    .at
                    .iter()
                    .filter_map(|(place, seq)| {
                        self.streams[*place]
                            .events
                            .iter()
                            .find(|recorded| recorded.seq == *seq)
                            .map(|recorded| recorded.event.clone())
                    })
                    .collect();
                Some(Ok(Decided::Accepted {
                    reply: stored.reply.clone(),
                    commits: stored.commits.clone(),
                    events,
                }))
            }
        }
    }

    /// What a host callback answered, or its fault, which halts the run.
    pub(super) fn host<T>(&mut self, answer: Result<T, Fault>) -> Result<T, Fault> {
        answer.inspect_err(|fault| self.fault(fault.clone()))
    }
}

/// The streams a command is for: its instance's, or each one its decision
/// reads, in the order it names them (upstream's `instancesOf`).
///
/// # Errors
/// Nothing in the model decides it, or a host callback's fault.
pub(crate) fn targets(
    model: &ModelDef,
    key: &Key,
    name: &str,
    command: &Val,
) -> Result<Vec<StreamRef>, Undecided> {
    match model.command(key, name)? {
        DecidedBy::Aggregate {
            aggregate,
            command: at,
        } => {
            let spec = &model.aggregates[aggregate];
            let id = (spec.commands[at].target)(command)?;
            Ok(vec![StreamRef::aggregate(spec.name.clone(), id)])
        }
        DecidedBy::Decision(at) => Ok((model.decisions[at].reads)(command)?
            .into_iter()
            .map(|(aggregate, id)| StreamRef::aggregate(aggregate, id))
            .collect()),
    }
}

/// What decides a command, found: an aggregate's instance, or a decision.
enum At {
    Aggregate {
        aggregate: usize,
        command: usize,
        id: String,
    },
    Decision {
        decision: usize,
        command: Name,
    },
}

/// Find what decides a command, sealing every value it carries still plain
/// as it arrives, before anything reads it (upstream's `settle`).
fn resolve(
    rt: &Shared,
    model: &ModelDef,
    key: &Key,
    name: &str,
    command: &mut Val,
) -> Result<At, Undecided> {
    let by = model.command(key, name)?;
    command.seal(&mut Seal::new());
    Ok(match by {
        DecidedBy::Aggregate {
            aggregate,
            command: at,
        } => {
            let target = &model.aggregates[aggregate].commands[at].target;
            let id = rt.borrow_mut().host(target(command))?;
            At::Aggregate {
                aggregate,
                command: at,
                id,
            }
        }
        DecidedBy::Decision(decision) => At::Decision {
            decision,
            command: Name::new(name),
        },
    })
}

/// Send a command to what decides it, as a client does (upstream's
/// `client.send`, Model.ts): in a span of its own, which the decide continues.
///
/// # Errors
/// As [`decide`].
pub(crate) fn send(
    rt: &Shared,
    key: &Key,
    name: &str,
    mut command: Val,
    meta: SendMeta,
    services: &Services,
) -> Result<Decided, Undecided> {
    let model = rt.borrow().model.clone();
    let at = resolve(rt, &model, key, name, &mut command)?;
    let telemetry = rt.borrow().telemetry.clone();
    let span = telemetry.start(|| traced::send_started(&model, &at, &meta, rt.borrow().now));
    let meta = SendMeta {
        trace: span
            .as_ref()
            .map(|span| span.context().clone())
            .or(meta.trace),
        ..meta
    };
    let decided = decide_at(rt, &model, &at, &command, &meta, services);
    traced::send_ended(&telemetry, span.as_ref(), &decided, rt.borrow().now);
    decided
}

/// Decide a command and record what it decided: why it could not be decided
/// at all, when it could not. Upstream's server side (Kernel.ts).
///
/// # Errors
/// Nothing in the model decides it, it reads an aggregate the model lacks,
/// it recorded an event its aggregate does not store, or a host callback's
/// fault (which halts the run).
pub(crate) fn decide(
    rt: &Shared,
    key: &Key,
    name: &str,
    mut command: Val,
    meta: &SendMeta,
    services: &Services,
) -> Result<Decided, Undecided> {
    let model = rt.borrow().model.clone();
    let at = resolve(rt, &model, key, name, &mut command)?;
    decide_at(rt, &model, &at, &command, meta, services)
}

/// Decide a command at what decides it, in its decide span, and record its metrics.
fn decide_at(
    rt: &Shared,
    model: &ModelDef,
    at: &At,
    command: &Val,
    meta: &SendMeta,
    services: &Services,
) -> Result<Decided, Undecided> {
    // Sent before under its id: its decider answers as it did, and decides nothing.
    if let Some(sent) = rt.borrow_mut().sent_before(model, at, meta) {
        return sent;
    }
    let telemetry = rt.borrow().telemetry.clone();
    let started = rt.borrow().now;
    let span = telemetry.start(|| traced::decide_started(model, at, meta, started));
    let cause = Rc::new(Cause {
        command_id: meta.command_id.clone(),
        correlation_id: meta.correlation_id.clone(),
        trace: span.as_ref().map(|span| span.context().clone()),
    });
    let deciding = Deciding {
        rt,
        model,
        command,
        cause: &cause,
        fingerprint: meta.fingerprint.as_ref(),
        services,
        span: span.as_ref(),
    };
    let decided = match at {
        At::Aggregate {
            aggregate,
            command: at,
            id,
        } => deciding.on_aggregate(*aggregate, *at, id),
        At::Decision { decision, .. } => deciding.on_decision(*decision),
    };
    traced::decided(
        &telemetry,
        model,
        at,
        span.as_ref(),
        &decided,
        started,
        rt.borrow().now,
    );
    decided
}

/// A command being decided: where, what, and the span it is decided in.
struct Deciding<'a> {
    rt: &'a Shared,
    model: &'a ModelDef,
    command: &'a Val,
    /// What the events it records carry.
    cause: &'a Rc<Cause>,
    /// What its receipt keeps to tell it apart (see [`SendMeta::fingerprint`]).
    fingerprint: Option<&'a Val>,
    services: &'a Services,
    span: Option<&'a crate::telemetry::ActiveSpan>,
}

impl Deciding<'_> {
    /// The time on the run's clock.
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(self.rt.borrow().now)
    }
}
