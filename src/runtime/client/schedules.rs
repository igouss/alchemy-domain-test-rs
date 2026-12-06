//! Scheduling commands on an aggregate's instance and cancelling them
//! (upstream's `client.schedule` and `client.unschedule`, Model.ts, over
//! InMemory.ts's `schedule` and `unschedule`), as a policy, a saga or a
//! host's embedder does.

use crate::dynamic::{AggregateSpec, Key, Name, StreamRef, Val};
use crate::effects::{Due, ScheduleReceipt, UnscheduleError, UnscheduleErrorKind, When};
use crate::model::{DecidedBy, Services};
use crate::runtime::{
    Armed, Inner, Parent, Resource, ScheduleKey, Scheduled, SendMeta, Shared, Start, Undecided,
    decide, die, targets,
};
use crate::telemetry::{DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart};
use crate::time::Timestamp;
use crate::vault::Seal;
use std::fmt;

/// A command to schedule, and who schedules it.
pub(crate) struct Scheduling<'a> {
    /// The command's name, and what the model knows it by.
    pub key: &'a Key,
    pub name: &'a str,
    pub command: Val,
    pub due: Due,
    /// The id the command is sent with when it fires, derived as a send's
    /// would be: a schedule's own, apart from the id it is scheduled under.
    pub command_id: String,
    /// The flow it belongs to.
    pub correlation_id: String,
    /// The span it is scheduled from, when a tracer recorded it.
    pub parent: Option<SpanContext>,
    /// The services the command is given when it fires.
    pub services: &'a Services,
}

/// Why a command could not be scheduled.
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
    let Scheduling {
        key,
        name,
        mut command,
        due,
        command_id,
        correlation_id,
        parent,
        services,
    } = scheduling;
    let model = rt.borrow().model.clone();
    let (aggregate, decides) = match model.command(key, name) {
        Ok(DecidedBy::Aggregate { aggregate, command }) => (aggregate, command),
        Ok(DecidedBy::Decision(at)) => {
            return Err(Unschedulable::Decision(model.decisions[at].name.clone()));
        }
        Err(problem) => return Err(Unschedulable::Undecided(problem.into())),
    };
    let stream = targets(&model, key, name, &command)
        .map_err(Unschedulable::Undecided)?
        .swap_remove(0);
    // Stored sealed, as upstream stores a scheduled command.
    command.seal(&mut Seal::new());
    let now = Timestamp::from_millis(rt.borrow().now);
    let at = match due.when {
        When::At(at) => at,
        When::After(after) => now.saturating_add(after),
    };
    let id = due.id.unwrap_or_else(|| command_id.clone());
    let armed = ScheduleKey {
        stream,
        id: id.clone(),
    };
    let spec = &model.aggregates[aggregate];
    let telemetry = rt.borrow().telemetry.clone();
    let span = telemetry.start(|| {
        schedule_span(
            spec,
            &spec.commands[decides].name,
            &command_id,
            &correlation_id,
            parent,
            now,
        )
    });
    let mut inner = rt.borrow_mut();
    inner
        .polling
        .access
        .write(Resource::Schedule(armed.clone()));
    // The same arming again (a policy or a step that ran again): left as it is.
    if let Some(same) = inner
        .armed
        .get(&armed)
        .filter(|armed| armed.command_id == command_id)
    {
        let at = same.at;
        drop(inner);
        telemetry.end(span.as_ref(), now, || SpanExit::Success);
        return Ok(ScheduleReceipt { command_id: id, at });
    }
    let meta = SendMeta {
        command_id: command_id.clone(),
        correlation_id,
        parent: (span.as_ref()).map_or(Parent::None, |span| Parent::Link(span.context().clone())),
        fingerprint: None,
    };
    let shown = format!("{name} ({})", armed.stream);
    inner.scheduled.retain(|s| s.armed != armed);
    inner.armed.insert(
        armed.clone(),
        Armed {
            command_id: command_id.clone(),
            at,
            cancelled: false,
        },
    );
    let order = inner.next();
    let firing = Firing {
        slot: armed.clone(),
        command_id: command_id.clone(),
        key: key.clone(),
        name: name.to_string(),
        command,
        meta,
        services: services.clone(),
    };
    inner.scheduled.push(Scheduled {
        at: at.millis(),
        name: shown,
        armed,
        command_id,
        order,
        start: firing.start(),
    });
    drop(inner);
    telemetry.end(span.as_ref(), now, || SpanExit::Success);
    Ok(ScheduleReceipt { command_id: id, at })
}

/// A scheduled command as it fires: the slot it was armed in, the id it is
/// sent with, the command, and how it is sent.
struct Firing {
    slot: ScheduleKey,
    command_id: String,
    key: Key,
    name: String,
    command: Val,
    meta: SendMeta,
    services: Services,
}

impl Firing {
    /// The task it runs once due: it decides the command, unless it was
    /// replaced or cancelled after it fell due.
    fn start(self) -> Start {
        Box::new(move |rt: &Shared| {
            let rt = rt.clone();
            Box::pin(async move {
                let Firing {
                    slot,
                    command_id,
                    key,
                    name,
                    command,
                    meta,
                    services,
                } = self;
                let current = {
                    let mut inner = rt.borrow_mut();
                    inner.polling.access.write(Resource::Schedule(slot.clone()));
                    (inner.armed.get(&slot))
                        .is_some_and(|armed| armed.command_id == command_id && !armed.cancelled)
                };
                if !current {
                    return;
                }
                // Accepted, its instance keeps its receipt: what `unschedule`
                // reads as executed. A scheduled command that is refused has
                // nothing left to do.
                match decide(&rt, &key, &name, command, &meta, &services) {
                    Ok(Ok(_)) => {}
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
        name: SpanName::Schedule {
            aggregate: aggregate.name.clone(),
            command: command.clone(),
        },
        kind: SpanKind::Client,
        parent,
        links: Vec::new(),
        attributes: vec![
            (
                DomainAttribute::Aggregate.into(),
                aggregate.name.as_str().into(),
            ),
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
    let now = Timestamp::from_millis(rt.borrow().now);
    let telemetry = rt.borrow().telemetry.clone();
    let span = telemetry.start(|| SpanStart {
        name: SpanName::Unschedule {
            aggregate: stream.origin().name().clone(),
        },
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
    let key = ScheduleKey {
        stream: stream.clone(),
        id: id.to_string(),
    };
    let cancelled = rt.borrow_mut().cancel(&key);
    telemetry.end(span.as_ref(), now, || match &cancelled {
        Ok(()) => SpanExit::Success,
        Err(error) => SpanExit::Failure(error.kind.tag().to_string()),
    });
    cancelled
}

impl Inner {
    /// Cancel the command scheduled in a slot, unless it ran or was cancelled.
    fn cancel(&mut self, key: &ScheduleKey) -> Result<(), UnscheduleError> {
        self.polling.access.write(Resource::Schedule(key.clone()));
        let refused = |kind| UnscheduleError {
            kind,
            stream: key.stream.clone(),
            command_id: key.id.clone(),
        };
        let Some(armed) = self.armed.get(key) else {
            return Err(refused(UnscheduleErrorKind::NotScheduled));
        };
        // It ran: its instance accepted the command it fired as.
        let executed = self
            .stream(&key.stream)
            .is_some_and(|instance| instance.receipts.contains_key(&armed.command_id));
        if executed {
            return Err(refused(UnscheduleErrorKind::AlreadyExecuted));
        }
        if armed.cancelled {
            return Err(refused(UnscheduleErrorKind::AlreadyCancelled));
        }
        if let Some(armed) = self.armed.get_mut(key) {
            armed.cancelled = true;
        }
        self.scheduled.retain(|s| s.armed != *key);
        Ok(())
    }
}
