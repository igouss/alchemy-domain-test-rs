//! Scheduling commands on an aggregate's instance and cancelling them
//! (upstream's `client.schedule` and `client.unschedule`, Model.ts, over
//! InMemory.ts's `schedule` and `unschedule`), as a policy, a saga or a
//! host's embedder does.

use crate::Timestamp;
use crate::block::{Name, StreamRef};
use crate::dynamic::{AggregateSpec, Key, Val};
use crate::effects::{Due, ScheduleReceipt, UnscheduleError, When};
use crate::model::{DecidedBy, Services};
use crate::runtime::{
    Inner, Parent, Resource, Run, ScheduleKey, ScheduleSlot, ScheduleState, SendMeta, Setup,
    Shared, Start, Undecided, decide, die, seal_with_vault,
};
use crate::telemetry::{DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart};
use std::fmt;
use std::rc::Rc;

pub(crate) struct Scheduling<'a> {
    pub key: &'a Key,
    pub command: Val,
    pub due: Due,
    /// The id the command is sent with when it fires, derived as a send's
    /// would be: a schedule's own, apart from the id it is scheduled under.
    pub command_id: String,
    pub correlation_id: Rc<str>,
    pub parent: Option<SpanContext>,
    /// The services the command is given when it fires.
    pub services: &'a Services,
}

#[derive(Clone, Debug)]
pub(crate) enum Unschedulable {
    /// The decision that decides it: only an aggregate's command is
    /// scheduled, as upstream's decision client has no `schedule`.
    Decision(Name),
    /// Nothing in the model decides it, or a host callback's fault.
    Undecided(Undecided),
}

impl fmt::Display for Unschedulable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unschedulable::Decision(decision) => write!(f, "{decision} cannot be scheduled"),
            Unschedulable::Undecided(undecided) => undecided.fmt(f),
        }
    }
}

/// Schedule a command on its instance under the id its `due` names, or
/// under its own: replacing what was scheduled there, pending or already
/// run, unless it is the same arming again (the same command id), which is
/// left as it is.
///
/// # Errors
/// What decides the command cannot schedule it, or nothing does.
pub(crate) fn schedule(
    rt: &Shared,
    scheduling: Scheduling<'_>,
) -> Result<ScheduleReceipt, Unschedulable> {
    let Scheduling { key, mut command, due, command_id, correlation_id, parent, services } =
        scheduling;
    let Setup { model, telemetry, .. } = &rt.setup;
    let (aggregate, decides) = match model.command(key) {
        Ok(DecidedBy::Aggregate { aggregate, command }) => (aggregate, command),
        Ok(DecidedBy::Decision(at)) => {
            return Err(Unschedulable::Decision(model.decisions[at].command.clone()));
        }
        Err(problem) => return Err(Unschedulable::Undecided(problem.into())),
    };
    let spec = &model.aggregates[aggregate];
    let target_id = rt
        .host((spec.commands[decides].target)(&command))
        .map_err(|fault| Unschedulable::Undecided(fault.into()))?;
    let stream = StreamRef::aggregate(spec.name.clone(), target_id);
    // Stored sealed, as upstream stores a scheduled command.
    seal_with_vault(rt, &mut command).map_err(Unschedulable::Undecided)?;
    let now = rt.now();
    let at = match due.when {
        When::At(at) => at,
        When::After(after) => now.saturating_add(after),
    };
    let id = due.id.unwrap_or_else(|| command_id.clone());
    let command_id: Rc<str> = command_id.into();
    let armed = ScheduleKey { stream, id: id.as_str().into() };
    let span = telemetry.start(|| {
        schedule_span(spec, &spec.commands[decides].name, &command_id, &correlation_id, parent, now)
    });
    rt.write_access(Resource::Schedule(armed.clone()));
    let mut inner = rt.state_mut();
    // The same arming again (a policy or a step that ran again): left as it is.
    if let Some(same) = inner.schedules.get(&armed).filter(|slot| slot.command_id == command_id) {
        let at = same.at;
        drop(inner);
        telemetry.end(span.as_ref(), now, || SpanExit::Success);
        return Ok(ScheduleReceipt { command_id: id, at });
    }
    let meta = SendMeta {
        command_id: command_id.clone(),
        correlation_id,
        parent: (span.as_ref()).map_or(Parent::None, |span| Parent::Link(span.context().clone())),
        named: false,
    };
    let shown = format!("{key} ({})", armed.stream);
    let order = inner.next();
    let firing = Firing {
        slot: armed.clone(),
        command_id: command_id.clone(),
        key: key.clone(),
        command,
        meta,
        services: services.clone(),
    };
    inner.schedules.insert(
        armed,
        ScheduleSlot {
            command_id,
            at,
            state: ScheduleState::Pending { order, name: shown, start: firing.start() },
        },
    );
    drop(inner);
    telemetry.end(span.as_ref(), now, || SpanExit::Success);
    Ok(ScheduleReceipt { command_id: id, at })
}

struct Firing {
    slot: ScheduleKey,
    command_id: Rc<str>,
    key: Key,
    command: Val,
    meta: SendMeta,
    services: Services,
}

impl ScheduleSlot {
    fn is_fired_for(&self, command_id: &str) -> bool {
        self.command_id.as_ref() == command_id && matches!(self.state, ScheduleState::Fired)
    }
}

impl Firing {
    /// The task it runs once due: it decides the command, unless it was
    /// replaced or cancelled after it fell due.
    fn start(self) -> Start {
        Box::new(move |rt: &Shared| {
            let rt = rt.clone();
            Box::pin(async move {
                let Firing { slot, command_id, key, command, meta, services } = self;
                let current = {
                    rt.write_access(Resource::Schedule(slot.clone()));
                    let inner = rt.state();
                    inner.schedules.get(&slot).is_some_and(|entry| entry.is_fired_for(&command_id))
                };
                if !current {
                    return;
                }
                // Accepted, mark the slot executed for `unschedule`. A scheduled
                // command that is refused leaves the slot as fired.
                match decide(&rt, &key, command, &meta, &services) {
                    Ok(Ok(Ok(_))) => {
                        let mut inner = rt.state_mut();
                        if let Some(entry) = inner.schedules.get_mut(&slot)
                            && entry.command_id == command_id
                        {
                            entry.state = ScheduleState::Executed;
                        }
                    }
                    Ok(Ok(Err(_))) => {}
                    Ok(Err(reused)) => die(&rt, reused.to_string()).await,
                    Err(problem) => die(&rt, problem.to_string()).await,
                }
            })
        })
    }
}

/// How the span of a command scheduled starts: a client's, in the one it
/// is scheduled from (upstream's `Domain.schedule`, Model.ts). The decide
/// it falls due as links to it.
fn schedule_span(
    aggregate: &AggregateSpec,
    command: &Name,
    command_id: &str,
    correlation: &str,
    parent: Option<SpanContext>,
    now: Timestamp,
) -> SpanStart {
    SpanStart {
        name: SpanName::Schedule { aggregate: aggregate.name.clone(), command: command.clone() },
        kind: SpanKind::Client,
        parent,
        links: Vec::new(),
        attributes: vec![
            (DomainAttribute::Aggregate.into(), aggregate.name.to_cow().into()),
            (DomainAttribute::CommandId.into(), command_id.into()),
            (DomainAttribute::CorrelationId.into(), correlation.into()),
        ],
        at: now,
    }
}

/// Cancel a pending scheduled command on an instance's stream by the id it
/// was scheduled under, in a client's span (upstream's `Domain.unschedule`,
/// Model.ts) in `parent`.
///
/// # Errors
/// Why there was nothing to cancel.
pub(crate) fn unschedule(
    rt: &Shared,
    stream: &StreamRef,
    id: &str,
    parent: Option<SpanContext>,
) -> Result<(), UnscheduleError> {
    let now = rt.now();
    let telemetry = &rt.setup.telemetry;
    let span = telemetry.start(|| SpanStart {
        name: SpanName::Unschedule { aggregate: stream.origin().name().clone() },
        kind: SpanKind::Client,
        parent,
        links: Vec::new(),
        attributes: vec![
            (DomainAttribute::Aggregate.into(), stream.name().into()),
            (DomainAttribute::Id.into(), stream.key().into()),
            (DomainAttribute::CommandId.into(), id.into()),
        ],
        at: now,
    });
    let key = ScheduleKey { stream: stream.clone(), id: id.into() };
    let cancelled = rt.state_mut().cancel(rt, &key);
    telemetry.end(span.as_ref(), now, || match &cancelled {
        Ok(()) => SpanExit::Success,
        Err(error) => SpanExit::Failure(error.tag().to_string()),
    });
    cancelled
}

impl Inner {
    /// Cancel the command scheduled in a slot, unless it ran or was cancelled.
    fn cancel(&mut self, rt: &Run, key: &ScheduleKey) -> Result<(), UnscheduleError> {
        rt.write_access(Resource::Schedule(key.clone()));
        let stream = key.stream.clone();
        let Some(slot) = self.schedules.get_mut(key) else {
            return Err(UnscheduleError::NotScheduled { stream, command_id: key.id.to_string() });
        };
        match slot.state {
            ScheduleState::Executed => {
                Err(UnscheduleError::AlreadyExecuted { stream, command_id: key.id.to_string() })
            }
            ScheduleState::Cancelled => {
                Err(UnscheduleError::AlreadyCancelled { stream, command_id: key.id.to_string() })
            }
            ScheduleState::Pending { .. } | ScheduleState::Fired => {
                slot.state = ScheduleState::Cancelled;
                Ok(())
            }
        }
    }
}
