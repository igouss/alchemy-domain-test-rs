//! The spans and metrics of a command (upstream's `Domain.send`, Model.ts,
//! and `Domain.decide`, Kernel.ts).

use crate::dynamic::{Name, StreamRef, Val};
use crate::model::ModelDef;
use crate::runtime::{RunTelemetry, millis_between};
use crate::telemetry::{
    ActiveSpan, Attributes, Counter, Decider, DomainAttribute, Histogram, Link, SpanExit, SpanKind,
    SpanName, SpanStart,
};
use crate::time::Timestamp;

use super::{At, Decided, Parent, SendMeta, Sent, Undecided};

/// What decides the command, as its spans name it; and what its metrics
/// count it under: the aggregate (or decision) and the command.
fn decider(model: &ModelDef, at: &At) -> (Decider, Name, Name) {
    match at {
        At::Aggregate {
            aggregate, command, ..
        } => {
            let spec = &model.aggregates[*aggregate];
            let command = spec.commands[*command].name.clone();
            let decider = Decider::Aggregate {
                aggregate: spec.name.clone(),
                command: command.clone(),
            };
            (decider, spec.name.clone(), command)
        }
        At::Decision { decision, command } => {
            let name = model.decisions[*decision].name.clone();
            (Decider::Decision(name.clone()), name, command.clone())
        }
    }
}

/// How a command's send span starts: a client's, in the span it was sent from.
pub(super) fn send_started(model: &ModelDef, at: &At, meta: &SendMeta, now: i64) -> SpanStart {
    let (decider, name, _) = decider(model, at);
    let mut attributes: Attributes = match at {
        At::Aggregate { id, .. } => vec![
            (DomainAttribute::Aggregate.into(), name.as_str().into()),
            (DomainAttribute::Id.into(), id.as_str().into()),
        ],
        At::Decision { .. } => vec![(DomainAttribute::Decision.into(), name.as_str().into())],
    };
    attributes.extend(meta_attributes(meta));
    SpanStart {
        name: SpanName::Send(decider),
        kind: SpanKind::Client,
        parent: meta.parent.context().cloned(),
        links: Vec::new(),
        attributes,
        at: Timestamp::from_millis(now),
    }
}

fn meta_attributes(meta: &SendMeta) -> Attributes {
    vec![
        (
            DomainAttribute::CommandId.into(),
            meta.command_id.as_str().into(),
        ),
        (
            DomainAttribute::CorrelationId.into(),
            meta.correlation_id.as_str().into(),
        ),
    ]
}

/// The send span ends with the command's outcome: a rejection is one, and
/// ends it as a success.
pub(super) fn send_ended(
    telemetry: &RunTelemetry,
    span: Option<&ActiveSpan>,
    sent: &Result<Sent, Undecided>,
    now: i64,
) {
    match (span, sent) {
        (Some(span), Ok(Ok(decided))) => span.set(DomainAttribute::Outcome, outcome(decided)),
        // Not applied, and answered so: an outcome, as upstream's span records it.
        (Some(span), Ok(Err(_))) => span.set(DomainAttribute::Outcome, "reused"),
        _ => {}
    }
    telemetry.end(span, Timestamp::from_millis(now), || match sent {
        Ok(_) => SpanExit::Success,
        Err(undecided) => SpanExit::Defect(undecided.to_string()),
    });
}

fn outcome(decided: &Decided) -> &str {
    match decided {
        Ok(_) => "accepted",
        Err(rejection) => rejection.tag(),
    }
}

fn exit(decided: &Result<Decided, Undecided>) -> SpanExit {
    match decided {
        Ok(_) => SpanExit::Success,
        Err(undecided) => SpanExit::Defect(undecided.to_string()),
    }
}

/// How a command's decide span starts: a server's, continuing the span it
/// was sent in, or linked to it when it was scheduled.
pub(super) fn decide_started(model: &ModelDef, at: &At, meta: &SendMeta, now: i64) -> SpanStart {
    let (decider, name, command) = decider(model, at);
    let mut attributes: Attributes = match at {
        At::Aggregate { id, .. } => vec![
            (DomainAttribute::Aggregate.into(), name.as_str().into()),
            (DomainAttribute::Command.into(), command.as_str().into()),
            (DomainAttribute::Id.into(), id.as_str().into()),
            (
                DomainAttribute::Stream.into(),
                StreamRef::aggregate(name.clone(), id.as_str())
                    .to_string()
                    .into(),
            ),
        ],
        At::Decision { .. } => vec![
            (DomainAttribute::Decision.into(), name.as_str().into()),
            (DomainAttribute::Command.into(), command.as_str().into()),
        ],
    };
    attributes.extend(meta_attributes(meta));
    let (parent, links) = match &meta.parent {
        Parent::None => (None, Vec::new()),
        Parent::Continue(trace) => (Some(trace.clone()), Vec::new()),
        Parent::Link(trace) => (
            None,
            vec![Link {
                context: trace.clone(),
                attributes: Attributes::new(),
            }],
        ),
    };
    SpanStart {
        name: SpanName::Decide(decider),
        kind: SpanKind::Server,
        parent,
        links,
        attributes,
        at: Timestamp::from_millis(now),
    }
}

/// The tags of the events a command records, when anything records them.
pub(super) fn tags(
    span: Option<&ActiveSpan>,
    telemetry: &RunTelemetry,
    events: &[Val],
) -> Vec<String> {
    if span.is_none() && !telemetry.records() {
        return Vec::new();
    }
    events.iter().map(|event| event.tag().to_string()).collect()
}

/// A command's events committed: its decide span says so (and, on an
/// aggregate's instance, has an event per event, with its `seq`), and the
/// events are counted by `aggregate`: the aggregate's name, or the decision's.
pub(super) fn committed(
    span: Option<&ActiveSpan>,
    telemetry: &RunTelemetry,
    aggregate: &Name,
    tags: &[String],
    version: Option<u64>,
    now: Timestamp,
) {
    if let Some(span) = span {
        span.set(DomainAttribute::Outcome, "accepted");
        span.set(DomainAttribute::Events, tags.len());
        if let Some(version) = version {
            span.set(DomainAttribute::Version, version);
            let first = version - tags.len() as u64;
            for (seq, tag) in (first + 1..).zip(tags) {
                span.event(tag, now, vec![(DomainAttribute::Seq.into(), seq.into())]);
            }
        }
    }
    for tag in tags {
        telemetry.count(Counter::Events, || {
            vec![
                (DomainAttribute::Aggregate, aggregate.to_string()),
                (DomainAttribute::Event, tag.clone()),
            ]
        });
    }
}

/// A command decided: its decide span ends, with the rejection's tag as its
/// outcome when it was rejected, and a command decided at all is counted
/// and timed.
pub(super) fn decided(
    telemetry: &RunTelemetry,
    model: &ModelDef,
    at: &At,
    span: Option<&ActiveSpan>,
    decided: &Result<Decided, Undecided>,
    started: i64,
    now: i64,
) {
    if let (Some(span), Ok(Err(rejection))) = (span, decided) {
        span.set(DomainAttribute::Outcome, rejection.tag());
    }
    let ended = Timestamp::from_millis(now);
    telemetry.end(span, ended, || exit(decided));
    let (true, Ok(decided)) = (telemetry.records(), decided) else {
        return;
    };
    let (_, aggregate, command) = self::decider(model, at);
    let of = || {
        vec![
            (DomainAttribute::Aggregate, aggregate.to_string()),
            (DomainAttribute::Command, command.to_string()),
        ]
    };
    telemetry.count(Counter::Commands, || {
        let mut attributes = of();
        attributes.push((DomainAttribute::Outcome, outcome(decided).to_string()));
        attributes
    });
    let duration = millis_between(Timestamp::from_millis(started), ended);
    telemetry.observe(Histogram::CommandDuration, duration, of);
}
