//! The spans and metrics of a command (upstream's `Domain.send`, Model.ts,
//! and `Domain.decide`, Kernel.ts).

use crate::Timestamp;
use crate::block::{Name, StreamRef};
use crate::dynamic::Val;
use crate::model::ModelDef;
use crate::runtime::{MetricOutcome, RunTelemetry, millis_between};
use crate::telemetry::{
    ActiveSpan, Attributes, Counter, Decider, DomainAttribute, Histogram, Link, SpanExit, SpanKind,
    SpanName, SpanStart,
};
use std::borrow::Cow;

use super::{At, Decided, Parent, SendMeta, Sent, Undecided};

/// What decides the command, as its spans name it; and what its metrics
/// count it under: the aggregate (or decision) and the command.
fn decider(model: &ModelDef, at: &At) -> (Decider, Name, Name) {
    match at {
        At::Aggregate { aggregate, command, .. } => {
            let spec = &model.aggregates[*aggregate];
            let command = spec.commands[*command].name.clone();
            let decider =
                Decider::Aggregate { aggregate: spec.name.clone(), command: command.clone() };
            (decider, spec.name.clone(), command)
        }
        At::Decision { decision, command } => {
            let name = model.decisions[*decision].command.clone();
            (Decider::Decision(name.clone()), name, command.clone())
        }
    }
}

/// How a command's send span starts: a client's, in the span it was sent from.
pub(super) fn send_started(
    model: &ModelDef,
    at: &At,
    meta: &SendMeta,
    now: Timestamp,
) -> SpanStart {
    let (decider, name, _) = decider(model, at);
    let mut attributes: Attributes = match at {
        At::Aggregate { id, .. } => vec![
            (DomainAttribute::Aggregate.into(), name.to_cow().into()),
            (DomainAttribute::Id.into(), id.as_str().into()),
        ],
        At::Decision { .. } => vec![(DomainAttribute::Decision.into(), name.to_cow().into())],
    };
    attributes.extend(meta_attributes(meta));
    SpanStart {
        name: SpanName::Send(decider),
        kind: SpanKind::Client,
        parent: meta.parent.context().cloned(),
        links: Vec::new(),
        attributes,
        at: now,
    }
}

fn meta_attributes(meta: &SendMeta) -> Attributes {
    vec![
        (DomainAttribute::CommandId.into(), (*meta.command_id).into()),
        (DomainAttribute::CorrelationId.into(), (*meta.correlation_id).into()),
    ]
}

/// The send span ends with the command's outcome: a rejection is one, and
/// ends it as a success.
pub(super) fn send_ended(
    telemetry: &RunTelemetry,
    span: Option<&ActiveSpan>,
    sent: &Result<Sent, Undecided>,
    now: Timestamp,
) {
    match (span, sent) {
        (Some(span), Ok(Ok(decided))) => {
            span.set(DomainAttribute::Outcome, outcome(decided).as_cow());
        }
        // Not applied, and answered so: an outcome, as upstream's span records it.
        (Some(span), Ok(Err(_))) => {
            span.set(DomainAttribute::Outcome, MetricOutcome::Reused.as_cow());
        }
        _ => {}
    }
    telemetry.end(span, now, || match sent {
        Ok(_) => SpanExit::Success,
        Err(undecided) => SpanExit::Defect(undecided.to_string()),
    });
}

fn outcome(decided: &Decided) -> MetricOutcome {
    match decided {
        Ok(_) => MetricOutcome::Accepted,
        Err(rejection) => MetricOutcome::Rejected(rejection.tag().to_string()),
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
pub(super) fn decide_started(
    model: &ModelDef,
    at: &At,
    meta: &SendMeta,
    now: Timestamp,
) -> SpanStart {
    let (decider, name, command) = decider(model, at);
    let mut attributes: Attributes = match at {
        At::Aggregate { id, .. } => vec![
            (DomainAttribute::Aggregate.into(), name.to_cow().into()),
            (DomainAttribute::Command.into(), command.to_cow().into()),
            (DomainAttribute::Id.into(), id.as_str().into()),
            (
                DomainAttribute::Stream.into(),
                StreamRef::aggregate(name.clone(), id.as_str()).to_string().into(),
            ),
        ],
        At::Decision { .. } => vec![
            (DomainAttribute::Decision.into(), name.to_cow().into()),
            (DomainAttribute::Command.into(), command.to_cow().into()),
        ],
    };
    attributes.extend(meta_attributes(meta));
    let (parent, links) = match &meta.parent {
        Parent::None => (None, Vec::new()),
        Parent::Continue(trace) => (Some(trace.clone()), Vec::new()),
        Parent::Link(trace) => {
            (None, vec![Link { context: trace.clone(), attributes: Attributes::new() }])
        }
    };
    SpanStart {
        name: SpanName::Decide(decider),
        kind: SpanKind::Server,
        parent,
        links,
        attributes,
        at: now,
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
        span.set(DomainAttribute::Outcome, MetricOutcome::Accepted.as_cow());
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
                (DomainAttribute::Aggregate, aggregate.to_cow()),
                (DomainAttribute::Event, Cow::Owned(tag.clone())),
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
    started: Timestamp,
    now: Timestamp,
) {
    if let (Some(span), Ok(Err(rejection))) = (span, decided) {
        span.set(
            DomainAttribute::Outcome,
            MetricOutcome::Rejected(rejection.tag().to_string()).as_cow(),
        );
    }
    telemetry.end(span, now, || exit(decided));
    let (true, Ok(decided)) = (telemetry.records(), decided) else {
        return;
    };
    let (_, aggregate, command) = self::decider(model, at);
    let of = || {
        vec![
            (DomainAttribute::Aggregate, aggregate.to_cow()),
            (DomainAttribute::Command, command.to_cow()),
        ]
    };
    telemetry.count(Counter::Commands, || {
        let mut attributes = of();
        attributes.push((DomainAttribute::Outcome, outcome(decided).as_cow()));
        attributes
    });
    let duration = millis_between(started, now);
    telemetry.observe(Histogram::CommandDuration, duration, of);
}

pub(super) fn receipt_started(
    aggregate: &Name,
    command: &Name,
    command_id: &str,
    parent: Option<crate::telemetry::SpanContext>,
    now: Timestamp,
) -> SpanStart {
    SpanStart {
        name: SpanName::Receipt { aggregate: aggregate.clone(), command: command.clone() },
        kind: SpanKind::Client,
        parent,
        links: Vec::new(),
        attributes: vec![
            (DomainAttribute::Aggregate.into(), aggregate.to_cow().into()),
            (DomainAttribute::CommandId.into(), command_id.into()),
        ],
        at: now,
    }
}

pub(super) fn receipt_ended(
    telemetry: &RunTelemetry,
    span: Option<&ActiveSpan>,
    found: &Result<
        Result<Option<crate::aggregate::Receipt<Val>>, crate::aggregate::CommandIdReused>,
        Undecided,
    >,
    now: Timestamp,
) {
    telemetry.end(span, now, || match found {
        Ok(Ok(_)) => SpanExit::Success,
        Ok(Err(reused)) => SpanExit::Failure(crate::Message::tag(reused).to_string()),
        Err(undecided) => SpanExit::Defect(undecided.to_string()),
    });
}
