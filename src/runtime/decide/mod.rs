//! Commands at their decider: an aggregate's instance, or a decision over
//! the instances it reads. Each is decided, then what it recorded commits.

mod aggregate;
mod decision;
mod invariants;
mod meta;
mod traced;

use invariants::BreaksInvariant;
pub(crate) use meta::{Parent, SendMeta};

use crate::aggregate::{CommandIdReused, Commit, Receipt};
use crate::definition::NotInModel;
use crate::dynamic::{
    Fault, Key, Name, StreamRef, UndeclaredDecision, UndeclaredEvent, UnreadRecord, Unstorable, Val,
};
use crate::message::Defect;
use crate::model::Services;
use crate::model::{DecidedBy, ModelDef};
use crate::time::Timestamp;
use crate::vault::{Seal, Unsealed};
use std::fmt;
use std::rc::Rc;

use super::{Cause, Inner, Setup, Shared};

/// How a command ended at its decider: its receipt (its reply, the streams
/// it was decided on, and the events it recorded, in order), or its rejection.
pub(crate) type Decided = Result<Receipt<Val>, Val>;

/// How a command sent ended: decided, or not applied, its caller having
/// named an id another command was accepted under.
pub(crate) type Sent = Result<Decided, CommandIdReused>;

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
    /// Its decider died (upstream's `UnhandledCommand`, say): nothing is
    /// recorded.
    Died(Defect),
    /// A host callback's fault, which halts the run.
    Faulted(Fault),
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
            Undecided::Died(defect) => defect.fmt(f),
            Undecided::Faulted(fault) => fault.halting().fmt(f),
            Undecided::Breaks(breaks) => breaks.fmt(f),
        }
    }
}

impl Inner {
    /// How the command's decider answered when it was sent before under
    /// its id (upstream's `sendResultOf` and `decisionReceiptOf`): its
    /// first receipt, with its events as they are now (a rewrite since
    /// changed them, or removed some). `None`: it was never accepted under
    /// the id (a rejection is decided again).
    ///
    /// # Errors
    /// Its caller named the id, and it is another command than the one
    /// first sent under it.
    fn sent_before(
        &mut self,
        model: &ModelDef,
        at: &At,
        meta: &SendMeta,
    ) -> Result<Option<Decided>, CommandIdReused> {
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
                self.polling
                    .access
                    .read(super::Resource::Stream(stream.clone()));
                let Some(found) = self.instance(*aggregate, instance) else {
                    return Ok(None);
                };
                let Some(stored) = found.receipts.get(id) else {
                    return Ok(None);
                };
                if let (Some(first), Some(again)) = (&stored.fingerprint, &meta.fingerprint)
                    && first != again
                {
                    return Err(CommandIdReused {
                        command_id: id.clone(),
                    });
                }
                let from = stored.version - stored.count;
                let events = (found.between(from, stored.version).iter())
                    .map(|recorded| recorded.event.clone())
                    .collect();
                Ok(Some(Ok(Receipt {
                    reply: stored.reply.clone(),
                    commits: vec![Commit {
                        stream,
                        version: stored.version,
                    }],
                    events,
                })))
            }
            At::Decision { decision, .. } => Ok(self.decided_before(*decision, id)),
        }
    }

    /// How a decision answered when the command was sent before under `id`.
    fn decided_before(&mut self, decision: usize, id: &str) -> Option<Decided> {
        let key = (decision, id.to_string());
        let read: Vec<StreamRef> = (self.decided.get(&key)?.commits.iter())
            .map(|commit| commit.stream.clone())
            .collect();
        for stream in read {
            self.polling.access.read(super::Resource::Stream(stream));
        }
        let stored = self.decided.get(&key)?;
        let events = (stored.at.iter())
            .filter_map(|&(place, seq)| Some(self.streams[place].recorded(seq)?.event.clone()))
            .collect();
        Some(Ok(Receipt {
            reply: stored.reply.clone(),
            commits: stored.commits.clone(),
            events,
        }))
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
/// Nothing in the model decides it, or a host callback's fault, which
/// halts the run.
pub(crate) fn targets(rt: &Shared, key: &Key, command: &Val) -> Result<Vec<StreamRef>, Undecided> {
    let model = &rt.setup.model;
    match model.command(key)? {
        DecidedBy::Aggregate {
            aggregate,
            command: at,
        } => {
            let spec = &model.aggregates[aggregate];
            let id = (spec.commands[at].target)(command);
            let id = rt.state_mut().host(id)?;
            Ok(vec![StreamRef::aggregate(spec.name.clone(), id)])
        }
        DecidedBy::Decision(at) => {
            let reads = (model.decisions[at].reads)(command);
            Ok((rt.state_mut().host(reads)?.into_iter())
                .map(|(aggregate, id)| StreamRef::aggregate(aggregate, id))
                .collect())
        }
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
fn resolve(rt: &Shared, model: &ModelDef, key: &Key, command: &mut Val) -> Result<At, Undecided> {
    let by = model.command(key)?;
    command.seal(&mut Seal::new());
    Ok(match by {
        DecidedBy::Aggregate {
            aggregate,
            command: at,
        } => {
            let target = &model.aggregates[aggregate].commands[at].target;
            let id = rt.state_mut().host(target(command))?;
            At::Aggregate {
                aggregate,
                command: at,
                id,
            }
        }
        DecidedBy::Decision(decision) => At::Decision {
            decision,
            command: key.name.clone(),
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
    mut command: Val,
    meta: SendMeta,
    services: &Services,
) -> Result<Sent, Undecided> {
    let Setup {
        model, telemetry, ..
    } = &rt.setup;
    let at = resolve(rt, model, key, &mut command)?;
    let span = telemetry.start(|| traced::send_started(model, &at, &meta, rt.now()));
    let meta = SendMeta {
        parent: span
            .as_ref()
            .map_or(meta.parent, |span| Parent::Continue(span.context().clone())),
        ..meta
    };
    let sent = decide_at(rt, model, &at, &command, &meta, services);
    traced::send_ended(telemetry, span.as_ref(), &sent, rt.now());
    sent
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
    mut command: Val,
    meta: &SendMeta,
    services: &Services,
) -> Result<Sent, Undecided> {
    let model = &rt.setup.model;
    let at = resolve(rt, model, key, &mut command)?;
    decide_at(rt, model, &at, &command, meta, services)
}

/// Decide a command at what decides it, in its decide span, and record its metrics.
fn decide_at(
    rt: &Shared,
    model: &ModelDef,
    at: &At,
    command: &Val,
    meta: &SendMeta,
    services: &Services,
) -> Result<Sent, Undecided> {
    // Sent before under its id: its decider answers as it did, and decides nothing.
    let before = rt.state_mut().sent_before(model, at, meta);
    if let Some(sent) = before.transpose() {
        return Ok(sent);
    }
    let telemetry = &rt.setup.telemetry;
    let started = rt.now();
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
        telemetry,
        model,
        at,
        span.as_ref(),
        &decided,
        started,
        rt.now(),
    );
    decided.map(Ok)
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
        self.rt.now().into()
    }
}
