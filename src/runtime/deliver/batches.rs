//! A projection's batches (upstream's InMemory.ts `process`): each key's
//! rows held in the order it was given them, and handed over a batch at a
//! time, in runs of one kind (Model.ts `projectionRuns`), each run ended,
//! the batch traced as upstream's `observeProjection` traces one.

use crate::Defect;
use crate::block::Name;
use crate::dynamic::{Handed, Handled, InputVal, ProjectionSpec, RewrittenVal, Stopped, Val};
use crate::projection::RewriteChange;
use crate::runtime::{ConsumerKind, Failure, Inner, MetricOutcome, Resource, Run, millis_between};
use crate::stream::StreamWrites;
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, Histogram, Link, SpanExit, SpanKind, SpanName, SpanStart,
};

use super::projections::{Revision, RevisionKind, RouteChange};
use super::{Delivery, keyed};

/// The rows of one projection key not handed over yet, in order.
pub(crate) struct Batch {
    projection: usize,
    key: String,
    rows: Vec<Row>,
}

/// A row of a key's input log.
pub(crate) enum Row {
    /// A delivery of the source at `source`, at `position`: an input per route.
    Input { source: usize, position: u64, routes: Vec<Option<Name>>, delivery: Delivery },
    /// What a rewrite changed of an input the key was given, for the
    /// `rewrite` handler of a projection that follows the source at `source`.
    Revision { source: usize, revision: Revision },
}

impl Row {
    /// The delivery as the key is given it now (as it was, when a rewrite
    /// removed it): what the batch's trace names.
    fn given(&self) -> &Delivery {
        match self {
            Row::Input { delivery, .. } => delivery,
            Row::Revision { revision, .. } => match &revision.kind {
                RevisionKind::Updated { after, .. } => after,
                RevisionKind::Removed { .. } => &revision.before,
            },
        }
    }

    fn is_revision(&self) -> bool {
        matches!(self, Row::Revision { .. })
    }
}

/// One input of a run, as a failure names it.
struct Shown<'a> {
    route: Option<&'a str>,
    given: &'a Delivery,
    rewritten: bool,
}

impl Shown<'_> {
    fn label(&self, projection: &Name, key: &str) -> String {
        let given = self.given;
        format!(
            "projection {projection}{} ← {}{} ({}#{})",
            keyed(key, self.route, given.source.key()),
            if self.rewritten { "rewritten " } else { "" },
            given.event.tag(),
            given.stream,
            given.seq
        )
    }
}

impl Inner {
    /// Take a row into its key's batch, and hand the batch over once it
    /// holds as many rows as the projection takes at once: whether every
    /// batch handed over here was handled. What a batch it holds will write,
    /// the unit that gave it writes, so a story tries it both before and
    /// after a read of it.
    pub(crate) fn take_in(&mut self, rt: &Run, p: usize, key: &str, row: Row) -> bool {
        let setup = &rt.setup;
        let size = self.projections[p].batch();
        let held = self.held.iter().position(|held| held.projection == p && held.key == key);
        let at = held.unwrap_or_else(|| {
            self.held.push(Batch { projection: p, key: key.to_string(), rows: Vec::new() });
            self.held.len() - 1
        });
        self.held[at].rows.push(row);
        if self.held[at].rows.len() < size {
            for stream in &setup.model.projections[p].writes {
                rt.write_access_with(|| Resource::Entries {
                    stream: stream.name.clone(),
                    key: key.into(),
                });
            }
            return true;
        }
        let batch = self.held.remove(at);
        self.handle(rt, batch)
    }

    /// Hand every batch the run holds over, in the order each was first held.
    pub(crate) fn hand_over(&mut self, rt: &Run) {
        for batch in std::mem::take(&mut self.held) {
            self.handle(rt, batch);
        }
    }

    /// Hand a batch over, in a span of its own: whether it was handled. A
    /// projection whose batch failed is built afresh, so the next batch it is
    /// handed writes nothing of this one.
    fn handle(&mut self, rt: &Run, batch: Batch) -> bool {
        let setup = &rt.setup;
        let Batch { projection: p, key, rows } = batch;
        let name = &setup.model.projections[p].name;
        let span = batch_started(rt, name, &key, &rows);
        let handled = self.runs(rt, p, &key, &rows);
        let ok = handled.is_ok();
        batch_ended(rt, name, span.as_ref(), &rows, handled);
        if !ok && !rt.has_fault() {
            match (setup.model.projections[p].build)(&mut setup.handlers.resources.borrow_mut()) {
                Ok(built) => self.projections[p] = built,
                Err(fault) => rt.fault(fault),
            }
        }
        ok
    }

    /// Hand a batch's rows over a run of one kind at a time, up to the first
    /// run that fails.
    fn runs(&mut self, rt: &Run, p: usize, key: &str, rows: &[Row]) -> Result<(), Defect> {
        let setup = &rt.setup;
        let projection = &setup.model.projections[p];
        for run in rows.chunk_by(|row, next| row.is_revision() == next.is_revision()) {
            let mut shown = Vec::new();
            let (handled, writes) = if run[0].is_revision() {
                let mut inputs = revisions(key, run, &mut shown);
                let handled = self.projections[p].rewrite(&mut inputs);
                (handled, inputs.into_iter().map(|input| input.writes).collect())
            } else {
                let mut inputs = inputs(key, run, &mut shown);
                let handled = self.projections[p].project(&mut inputs);
                (handled, inputs.into_iter().map(|input| input.writes).collect())
            };
            self.run_ended(rt, projection, key, &shown, handled, writes)?;
        }
        Ok(())
    }

    /// Apply what a run's inputs wrote, in order; or fail it with what stopped
    /// it, applying none of it, as upstream leaves a failed batch unprocessed.
    fn run_ended(
        &mut self,
        rt: &Run,
        projection: &ProjectionSpec,
        key: &str,
        shown: &[Shown<'_>],
        handled: Handled,
        writes: Vec<StreamWrites>,
    ) -> Result<(), Defect> {
        let stopped = match handled {
            Ok(handled) => handled.err(),
            Err(fault) => {
                let defect = fault.defect();
                rt.fault(fault);
                return Err(defect);
            }
        };
        let Some(Stopped { input, defect }) = stopped else {
            for (input, writes) in shown.iter().zip(writes) {
                let label = || input.label(&projection.name, key);
                self.apply_writes(rt, projection, key, input.given, writes, &label)?;
            }
            return Ok(());
        };
        let task = input.map_or_else(
            || {
                let (n, s) = (shown.len(), if shown.len() == 1 { "" } else { "s" });
                format!("projection {} [{key}] ← flush ({n} input{s})", projection.name)
            },
            |at| shown[at].label(&projection.name, key),
        );
        self.failures.push(Failure::Died { task, defect: defect.clone() });
        Err(defect)
    }
}

/// Start the span of one projection batch, for one key (upstream's
/// `observeProjection`, Model.ts). It starts a trace of its own, linked
/// to the span that committed each row it handles; it names its flow
/// only when all its rows are of one.
fn batch_started(rt: &Run, projection: &Name, key: &str, rows: &[Row]) -> Option<ActiveSpan> {
    rt.setup.telemetry.start(|| {
        let mut links = Vec::new();
        let mut flows: Vec<&str> = Vec::new();
        for given in rows.iter().map(Row::given) {
            let correlation: &str = &given.cause.correlation_id;
            if !flows.contains(&correlation) {
                flows.push(correlation);
            }
            links.extend(given.cause.trace.iter().map(|trace| Link {
                context: trace.clone(),
                attributes: vec![
                    (DomainAttribute::CorrelationId.into(), correlation.into()),
                    (DomainAttribute::Stream.into(), (*given.stream).into()),
                    (DomainAttribute::Seq.into(), given.seq.into()),
                ],
            }));
        }
        let mut attributes = vec![
            (DomainAttribute::Projection.into(), projection.to_cow().into()),
            (DomainAttribute::Key.into(), key.into()),
            (DomainAttribute::Batch.into(), rows.len().into()),
        ];
        if let [flow] = flows.as_slice() {
            attributes.push((DomainAttribute::CorrelationId.into(), (*flow).into()));
        }
        let flows: Vec<String> = flows.into_iter().map(str::to_string).collect();
        attributes.push((DomainAttribute::CorrelationIds.into(), flows.into()));
        SpanStart {
            name: SpanName::Projection(projection.clone()),
            kind: SpanKind::Consumer,
            parent: None,
            links,
            attributes,
            at: rt.now(),
        }
    })
}

/// End the span of one projection batch, and record its metrics: the
/// lag of each row, its size, and how the run went.
fn batch_ended(
    rt: &Run,
    projection: &Name,
    span: Option<&ActiveSpan>,
    rows: &[Row],
    handled: Result<(), Defect>,
) {
    let telemetry = &rt.setup.telemetry;
    let now = rt.now();
    let consumer = || {
        vec![
            (DomainAttribute::Kind, ConsumerKind::Projection.as_cow()),
            (DomainAttribute::Consumer, projection.to_cow()),
        ]
    };
    for given in rows.iter().map(Row::given) {
        telemetry.observe(Histogram::Lag, millis_between(given.at, now), consumer);
    }
    telemetry.observe(Histogram::ProjectionBatchSize, rows.len() as u64, || {
        vec![(DomainAttribute::Consumer, projection.to_cow())]
    });
    let outcome = if handled.is_ok() { MetricOutcome::Ok } else { MetricOutcome::Failed };
    telemetry.count(Counter::Runs, || {
        let mut attributes = consumer();
        attributes.push((DomainAttribute::Outcome, outcome.as_cow()));
        attributes
    });
    telemetry.end(span, now, || match handled {
        Ok(()) => SpanExit::Success,
        Err(defect) => SpanExit::Defect(defect.to_string()),
    });
}

/// A run of ordinary rows as its inputs, one per route each row takes.
fn inputs<'a>(
    key: &'a str,
    run: &'a [Row],
    shown: &mut Vec<Shown<'a>>,
) -> Vec<Handed<InputVal<'a>>> {
    let mut inputs = Vec::new();
    for row in run {
        let Row::Input { source, position, routes, delivery } = row else {
            continue;
        };
        for route in routes {
            shown.push(Shown { route: route.as_deref(), given: delivery, rewritten: false });
            let input = InputVal {
                key,
                route: route.as_deref(),
                source: &delivery.source,
                event: &delivery.event,
                state: &delivery.state,
                envelope: delivery.envelope(),
                position: *position,
            };
            inputs.push(Handed { source: *source, input, writes: StreamWrites::default() });
        }
    }
    inputs
}

/// A run of revisions as their inputs, one per route each had or has: the
/// event as the route had it and has it, and the source's state now, unless
/// the event is gone.
fn revisions<'a>(
    key: &'a str,
    run: &'a [Row],
    shown: &mut Vec<Shown<'a>>,
) -> Vec<Handed<RewrittenVal<'a>>> {
    let mut inputs = Vec::new();
    for row in run {
        let Row::Revision { source, revision } = row else {
            continue;
        };
        let given = row.given();
        let mut push = |route: Option<&'a str>, change: RewriteChange<'a, Val, Val>| {
            shown.push(Shown { route, given, rewritten: true });
            let input = RewrittenVal {
                key,
                route,
                source: &given.source,
                envelope: given.envelope(),
                change,
                position: revision.position,
            };
            inputs.push(Handed { source: *source, input, writes: StreamWrites::default() });
        };
        match &revision.kind {
            RevisionKind::Removed { routes } => {
                for route in routes {
                    push(
                        route.as_deref(),
                        RewriteChange::Removed { before: &revision.before.event },
                    );
                }
            }
            RevisionKind::Updated { after, routes } => {
                for route_change in routes {
                    let (route, change) = match route_change {
                        RouteChange::Kept(route) => (
                            route.as_deref(),
                            RewriteChange::Replaced {
                                before: &revision.before.event,
                                after: &after.event,
                                state: &after.state,
                            },
                        ),
                        RouteChange::Removed(route) => (
                            route.as_deref(),
                            RewriteChange::Removed { before: &revision.before.event },
                        ),
                        RouteChange::Added(route) => (
                            route.as_deref(),
                            RewriteChange::Added { event: &after.event, state: &after.state },
                        ),
                    };
                    push(route, change);
                }
            }
        }
    }
    inputs
}
