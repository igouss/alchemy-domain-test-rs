//! Delivery to projections: each input in order per key, and what a
//! rewrite changed handed to their `rewrite` handlers.

use crate::dynamic::{
    EntryVal, InputVal, Name, ProjectionSourceSpec, ProjectionSpec, Rewriter, RewrittenVal, Val,
};
use crate::message::Defect;
use crate::projection::{StreamWrites, Write};
use crate::runtime::{Failure, Inner, Resource, RunTelemetry, Setup, millis_between};
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, Histogram, Link, SpanExit, SpanKind, SpanName, SpanStart,
};
use crate::time::Timestamp;
use crate::vault::Unsealed;
use std::rc::Rc;

use super::{Delivery, DeliveryId, by_key, keyed};

/// One input a projection was given: the projection and its source (by
/// their places in the model), the key and route, its position in the key's
/// input log, and the delivery itself.
#[derive(Clone)]
pub(crate) struct Logged {
    pub projection: usize,
    pub source: usize,
    pub key: String,
    pub route: Option<Name>,
    pub position: u64,
    pub delivery: Delivery,
}

/// A row of a key's input log a rewrite added, for a projection's `rewrite`
/// handler: the delivery as the key was given it, and as it would be given
/// now (none: no longer), with each route it took or takes. Its routes share
/// its position.
pub(crate) struct Revision {
    pub key: String,
    pub position: u64,
    pub routes: Vec<RouteChange>,
    pub before: Delivery,
    pub after: Option<Delivery>,
}

/// One route of a revision: the key was given the event on it before and
/// is now, only before, or only now.
pub(crate) enum RouteChange {
    Kept(Option<Name>),
    Removed(Option<Name>),
    Added(Option<Name>),
}

impl Inner {
    /// The keys and routes a projection's source hands a delivery to: none
    /// when it does not consume it.
    pub(super) fn routes(
        &mut self,
        source: &ProjectionSourceSpec,
        delivery: &Delivery,
    ) -> Vec<(String, Vec<Option<Name>>)> {
        if !source.on.holds(delivery.event.tag()) {
            return Vec::new();
        }
        match self.answered((source.consumes)(&delivery.event)) {
            Some(true) => {}
            Some(false) | None => return Vec::new(),
        }
        self.answered((source.keys)(&delivery.delivered()))
            .map_or_else(Vec::new, by_key)
    }

    /// Hand one delivery to a projection, upstream's `projectionInputs`: per
    /// key (one position in its input log), an input per route, each handled
    /// as it arrives. What it appends goes to the input's key, once it is
    /// handled. Each input is logged, for a rewrite to say what it changed.
    /// Each key's inputs are one batch, traced as upstream traces one.
    pub(super) fn project(&mut self, setup: &Setup, p: usize, s: usize, delivery: &Delivery) {
        let projection = &setup.model.projections[p];
        for (key, routes) in self.routes(&projection.sources[s], delivery) {
            if !self.hand_over(setup, p, s, delivery, &key, routes) {
                return;
            }
        }
    }

    /// Hand one delivery to a projection for one key, one batch: whether it
    /// was handled (the run failed if not).
    pub(in crate::runtime) fn hand_over(
        &mut self,
        setup: &Setup,
        p: usize,
        s: usize,
        delivery: &Delivery,
        key: &str,
        routes: Vec<Option<Name>>,
    ) -> bool {
        let name = &setup.model.projections[p].name;
        let span = self.batch_started(&setup.telemetry, name, key, delivery);
        let handled = self.project_key(setup, p, s, delivery, key, routes);
        let ok = handled.is_ok();
        self.batch_ended(&setup.telemetry, name, span.as_ref(), delivery, handled);
        ok
    }

    /// Start the span of one projection batch: one delivery, for one key
    /// (upstream's `observeProjection`, Model.ts). It starts a trace of its
    /// own, linked to the span that committed what it handles.
    fn batch_started(
        &self,
        telemetry: &RunTelemetry,
        projection: &Name,
        key: &str,
        delivery: &Delivery,
    ) -> Option<ActiveSpan> {
        telemetry.start(|| {
            let cause = &delivery.cause;
            let correlation = cause.correlation_id.as_str();
            let links = cause
                .trace
                .iter()
                .map(|trace| Link {
                    context: trace.clone(),
                    attributes: vec![
                        (DomainAttribute::CorrelationId.into(), correlation.into()),
                        (DomainAttribute::Stream.into(), (*delivery.stream).into()),
                        (DomainAttribute::Seq.into(), delivery.seq.into()),
                    ],
                })
                .collect();
            SpanStart {
                name: SpanName::Projection(projection.clone()),
                kind: SpanKind::Consumer,
                parent: None,
                links,
                attributes: vec![
                    (
                        DomainAttribute::Projection.into(),
                        projection.as_str().into(),
                    ),
                    (DomainAttribute::Key.into(), key.into()),
                    (DomainAttribute::Batch.into(), 1_i64.into()),
                    // One input is one flow.
                    (DomainAttribute::CorrelationId.into(), correlation.into()),
                    (
                        DomainAttribute::CorrelationIds.into(),
                        vec![correlation.to_string()].into(),
                    ),
                ],
                at: self.now.into(),
            }
        })
    }

    /// End the span of one projection batch, and record its metrics: the
    /// lag of its input, its size, and how the run went.
    fn batch_ended(
        &self,
        telemetry: &RunTelemetry,
        projection: &Name,
        span: Option<&ActiveSpan>,
        delivery: &Delivery,
        handled: Result<(), Defect>,
    ) {
        let now = self.now;
        let consumer = || {
            vec![
                (DomainAttribute::Kind, "projection".to_string()),
                (DomainAttribute::Consumer, projection.to_string()),
            ]
        };
        telemetry.observe(Histogram::Lag, millis_between(delivery.at, now), consumer);
        telemetry.observe(Histogram::ProjectionBatchSize, 1, || {
            vec![(DomainAttribute::Consumer, projection.to_string())]
        });
        let outcome = if handled.is_ok() { "ok" } else { "failed" };
        telemetry.count(Counter::Runs, || {
            let mut attributes = consumer();
            attributes.push((DomainAttribute::Outcome, outcome.to_string()));
            attributes
        });
        telemetry.end(span, now, || match handled {
            Ok(()) => SpanExit::Success,
            Err(defect) => SpanExit::Defect(defect.to_string()),
        });
    }

    /// Hand one delivery to a projection for one key, an input per route:
    /// the defect the projection died with, if it did (the run failed with it).
    fn project_key(
        &mut self,
        setup: &Setup,
        p: usize,
        s: usize,
        delivery: &Delivery,
        key: &str,
        routes: Vec<Option<Name>>,
    ) -> Result<(), Defect> {
        let model = &setup.model;
        let projection = &model.projections[p];
        let handler = &setup.handlers.projections[p];
        let source_id = delivery.source.key();
        let position = self.next_position(p, key);
        for route in routes {
            if model.keeps_journal() {
                self.inputs.push(Logged {
                    projection: p,
                    source: s,
                    key: key.to_string(),
                    route: route.clone(),
                    position,
                    delivery: delivery.clone(),
                });
            }
            let input = InputVal {
                key,
                route: route.as_deref(),
                source: &delivery.source,
                event: &delivery.event,
                state: &delivery.state,
                envelope: delivery.envelope(),
                position,
            };
            let mut writes = StreamWrites::default();
            let outcome = match handler.project(s, &input, &mut writes) {
                Ok(outcome) => outcome,
                Err(fault) => {
                    let defect = fault.defect();
                    self.fault(fault);
                    return Err(defect);
                }
            };
            let label = || {
                format!(
                    "projection {}{} ← {} ({}#{})",
                    projection.name,
                    keyed(key, route.as_deref(), source_id),
                    delivery.event.tag(),
                    delivery.stream,
                    delivery.seq
                )
            };
            if let Err(defect) = outcome {
                self.failures.push(Failure::Died {
                    task: label(),
                    defect: defect.clone(),
                });
                return Err(defect);
            }
            self.apply_writes(projection, key, delivery, writes, &label)?;
        }
        Ok(())
    }

    /// Hand a projection's `rewrite` handler, when it follows the source, a
    /// row a rewrite added to a key's input log, an input per route, and
    /// apply what it writes on the key. A batch of its own, traced as one,
    /// linked to the span that committed the event.
    pub(in crate::runtime) fn follow(
        &mut self,
        setup: &Setup,
        p: usize,
        s: usize,
        revision: &Revision,
    ) {
        let Some(rewrite) = setup.handlers.projections[p].rewriter(s) else {
            return;
        };
        let given = revision.after.as_ref().unwrap_or(&revision.before);
        let projection = &setup.model.projections[p];
        let telemetry = &setup.telemetry;
        let span = self.batch_started(telemetry, &projection.name, &revision.key, given);
        let followed = self.follow_routes(projection, &rewrite, revision, given);
        self.batch_ended(telemetry, &projection.name, span.as_ref(), given, followed);
    }

    /// Hand the `rewrite` handler each route's input of a revision: the
    /// event as the route had it and has it (none where it did not, or does
    /// not), and the source's state now, unless the event is gone.
    fn follow_routes(
        &mut self,
        projection: &ProjectionSpec,
        rewrite: &Rewriter<'_>,
        revision: &Revision,
        given: &Delivery,
    ) -> Result<(), Defect> {
        let was = Some(&revision.before.event);
        let now = revision.after.as_ref().map(|delivery| &delivery.event);
        for change in &revision.routes {
            let (route, before, after) = match change {
                RouteChange::Kept(route) => (route.as_deref(), was, now),
                RouteChange::Removed(route) => (route.as_deref(), was, None),
                RouteChange::Added(route) => (route.as_deref(), None, now),
            };
            let input = RewrittenVal {
                key: &revision.key,
                route,
                source: &given.source,
                envelope: given.envelope(),
                before,
                after,
                state: revision.after.as_ref().map(|delivery| &delivery.state),
                position: revision.position,
            };
            let mut writes = StreamWrites::default();
            match rewrite(&input, &mut writes) {
                Ok(outcome) => {
                    self.follow_written(projection, revision, route, given, outcome, writes)?;
                }
                Err(fault) => {
                    let defect = fault.defect();
                    self.fault(fault);
                    return Err(defect);
                }
            }
        }
        Ok(())
    }

    /// Apply what a projection's `rewrite` handler wrote for one input,
    /// or fail the run with its defect (and say it).
    fn follow_written(
        &mut self,
        projection: &ProjectionSpec,
        revision: &Revision,
        route: Option<&str>,
        given: &Delivery,
        outcome: Result<(), Defect>,
        writes: StreamWrites,
    ) -> Result<(), Defect> {
        let label = || {
            format!(
                "projection {}{} ← rewritten {} ({}#{})",
                projection.name,
                keyed(&revision.key, route, given.source.key()),
                given.event.tag(),
                given.stream,
                given.seq
            )
        };
        if let Err(defect) = outcome {
            self.failures.push(Failure::Died {
                task: label(),
                defect: defect.clone(),
            });
            return Err(defect);
        }
        self.apply_writes(projection, &revision.key, given, writes, &label)
    }

    /// Apply what a projection's handler wrote for the input `given` on
    /// `key`, in the order it wrote (upstream's `Stream.append` and
    /// `Stream.rewrite` write as they are called, in either handler): an
    /// entry appended for the input, after every entry the key has, or the
    /// events that take the place of those appended for it. A write to a
    /// stream the projection does not list in its `writes` fails the run
    /// (`ForeignAppend`), as does one that holds a value still plain
    /// (`UnsealedAppend`); what it wrote before stays.
    fn apply_writes(
        &mut self,
        projection: &ProjectionSpec,
        key: &str,
        given: &Delivery,
        writes: StreamWrites,
        label: &dyn Fn() -> String,
    ) -> Result<(), Defect> {
        for write in writes.pending {
            let (stream, events) = match &write {
                Write::Append { stream, event } => (stream, std::slice::from_ref(event)),
                Write::Replace { stream, events } => (stream, events.as_slice()),
            };
            if !projection.writes.contains(stream) {
                let failure = Failure::ForeignAppend {
                    task: label(),
                    stream: stream.name.clone(),
                };
                let defect = Defect::new(failure.to_string());
                self.failures.push(failure);
                return Err(defect);
            }
            if let Err(unsealed) = Unsealed::check(events) {
                let failure = Failure::UnsealedAppend {
                    task: label(),
                    unsealed,
                };
                let defect = Defect::new(failure.to_string());
                self.failures.push(failure);
                return Err(defect);
            }
            let stream = stream.name.clone();
            match write {
                Write::Append { event, .. } => {
                    self.append_entry(&stream, key, &given.id, event, given.at.into());
                }
                Write::Replace { events, .. } => {
                    self.replace_entries(&stream, key, &given.id, events, given.at.into());
                }
            }
            self.polling.access.write(Resource::Entries {
                stream,
                key: key.to_string(),
            });
        }
        Ok(())
    }

    /// An entry appended on a key for the input `from`, next in its `seq`.
    fn append_entry(
        &mut self,
        stream: &Name,
        key: &str,
        from: &Rc<DeliveryId>,
        event: Val,
        at: Timestamp,
    ) {
        let slot = (stream.clone(), key.to_string());
        let meta = self.entry_meta.entry(slot.clone()).or_default();
        meta.top += 1;
        meta.from.push(from.clone());
        let seq = meta.top;
        (self.entries.entry(slot).or_default()).push(EntryVal { event, seq, at });
    }

    /// A key's entries once a replacement is taken: upstream's
    /// `reviseEntries` (Platform.ts). Each entry appended for the input takes
    /// the next of `events` and keeps its `seq`, one with no event left is
    /// removed, and an event with no entry left is appended.
    fn replace_entries(
        &mut self,
        stream: &Name,
        key: &str,
        from: &Rc<DeliveryId>,
        events: Vec<Val>,
        at: Timestamp,
    ) {
        let slot = (stream.clone(), key.to_string());
        let entries = self.entries.entry(slot.clone()).or_default();
        let keyed = self.entry_meta.entry(slot).or_default();
        let mut events = events.into_iter();
        let old: Vec<(EntryVal, Rc<DeliveryId>)> = std::mem::take(entries)
            .into_iter()
            .zip(std::mem::take(&mut keyed.from))
            .collect();
        for (entry, source) in old {
            if source == *from {
                let Some(event) = events.next() else {
                    continue;
                };
                entries.push(EntryVal { event, ..entry });
            } else {
                entries.push(entry);
            }
            keyed.from.push(source);
        }
        for event in events {
            keyed.top += 1;
            entries.push(EntryVal {
                event,
                seq: keyed.top,
                at,
            });
            keyed.from.push(from.clone());
        }
    }
}
