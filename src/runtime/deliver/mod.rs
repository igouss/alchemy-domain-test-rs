//! Deliveries: each committed or emitted event on its way to the views,
//! projections and policies of its source (upstream's fan-out), and the
//! replay a rewrite runs to rebuild the views.

mod batches;
mod policies;
mod projections;
mod views;

use super::{Cause, Holding, Inner, Run};
use crate::aggregate::EnvelopeBuf;
use crate::block::{Name, StreamRef};
use crate::dynamic::{DeliveryVal, ProjectionSourceSpec, Val};
use crate::model::ModelDef;
use crate::telemetry::{Attributes, DomainAttribute};
use crate::view::To;
use crate::{Envelope, Timestamp};
use std::collections::VecDeque;
use std::fmt;
use std::rc::Rc;

pub(crate) use batches::{Batch, Row};
pub(crate) use policies::Handling;
pub(crate) use projections::{Logged, Revision, RevisionKind, RouteChange};
pub(crate) use views::{EmissionVal, FoldMode, ViewKeyState};

/// What a rewrite replays to rebuild views and revise projections: every
/// committed delivery and every projection input logged, in order.
#[derive(Default)]
pub(crate) struct RewriteJournal {
    pub deliveries: Vec<Delivery>,
    pub inputs: Vec<Logged>,
}

/// An event on its way to the views, projections and policies of its
/// source: an aggregate's committed event, or a view's emitted one.
#[derive(Clone)]
pub(crate) struct Delivery {
    /// Names the event wherever it is replayed.
    pub id: Rc<DeliveryId>,
    pub provenance: Provenance,
    /// The instance (or the view key) it came from.
    pub source: StreamRef,
    /// The source's stream, `Aggregate/id` or `View/key`, as labels and envelopes show it.
    pub stream: Rc<str>,
    pub seq: u64,
    pub at: Timestamp,
    /// What recorded the event (or the one a view emitted it for).
    pub cause: Rc<Cause>,
    pub event: Val,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: Val,
}

impl Delivery {
    fn delivered(&self) -> DeliveryVal<'_> {
        DeliveryVal {
            source: &self.source,
            event: &self.event,
            state: &self.state,
            envelope: self.envelope(),
        }
    }

    /// What a reaction to it is annotated with (upstream's `deliveryAttributes`, Kernel.ts).
    fn attributes(&self) -> Attributes {
        vec![
            (DomainAttribute::Source.into(), (*self.stream).into()),
            (DomainAttribute::Seq.into(), self.seq.into()),
            (DomainAttribute::Event.into(), self.event.tag().into()),
            (DomainAttribute::CommandId.into(), (*self.cause.command_id).into()),
            (DomainAttribute::CorrelationId.into(), (*self.cause.correlation_id).into()),
        ]
    }

    fn envelope(&self) -> Envelope<'_> {
        Envelope::new(
            self.source.key(),
            &self.stream,
            self.seq,
            self.at,
            &self.cause.command_id,
            &self.cause.correlation_id,
        )
    }

    pub(super) fn envelope_buf(&self) -> EnvelopeBuf {
        EnvelopeBuf::new(
            self.source.key_arc(),
            self.stream.clone(),
            self.seq,
            self.at,
            self.cause.command_id.clone(),
            self.cause.correlation_id.clone(),
        )
    }
}

/// What recorded a delivered event. All but `Decided` is history (upstream's
/// `history`): it reaches views and projections, never policies, and a
/// view's fold of it is not traced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Provenance {
    /// A command.
    Decided,
    /// A `given` step, or a view emitting for history.
    Given,
    /// A compaction's roll-up of the events up to `replaces`: a view key
    /// that folded any of those never folds it.
    Rollup { replaces: u64 },
}

impl Provenance {
    pub(crate) fn is_history(self) -> bool {
        self != Provenance::Decided
    }

    /// What a view emits for an event of this provenance.
    pub(crate) fn emitted(self) -> Provenance {
        match self {
            Provenance::Rollup { .. } => Provenance::Given,
            other => other,
        }
    }
}

/// Names a delivered event wherever the journal is replayed: the committed
/// event it comes from, and for an emitted one, each view key that emitted
/// it on the way there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DeliveryId {
    /// The committed event's stream, `Aggregate/id`.
    pub stream: Rc<str>,
    pub seq: u64,
    /// For an emitted event: each view and key that emitted it, and which of
    /// that key's emissions for the delivery before it it was (from 1).
    pub emitted: Vec<(Name, String, u64)>,
}

impl DeliveryId {
    pub(crate) fn committed(stream: Rc<str>, seq: u64) -> Self {
        DeliveryId { stream, seq, emitted: Vec::new() }
    }

    /// The `n`th event a view key emitted for this delivery.
    #[must_use]
    pub(crate) fn emitted(&self, view: &Name, key: &str, n: u64) -> Self {
        let mut emitted = self.emitted.clone();
        emitted.push((view.clone(), key.to_string(), n));
        DeliveryId { stream: self.stream.clone(), seq: self.seq, emitted }
    }
}

/// Targets grouped by key: routes to one key together, keys in the order they first appear.
fn by_key(targets: Vec<To>) -> Vec<(String, Vec<Option<Name>>)> {
    let mut keys: Vec<(String, Vec<Option<Name>>)> = Vec::new();
    for to in targets {
        match keys.iter_mut().find(|(key, _)| *key == to.key) {
            Some((_, routes)) => routes.push(to.route),
            None => keys.push((to.key, vec![to.route])),
        }
    }
    keys
}

/// How a target is labelled after its name: ` [key via route]`, ` [key]` when
/// the key is not the source's id, or nothing.
pub(crate) fn keyed<'a>(
    key: &'a str,
    route: Option<&'a str>,
    source_id: &'a str,
) -> impl fmt::Display + 'a {
    fmt::from_fn(move |f| match route {
        Some(route) => write!(f, " [{key} via {route}]"),
        None if key != source_id => write!(f, " [{key}]"),
        None => Ok(()),
    })
}

/// Each source of the model's projections that consumes a delivery's
/// source: the projection's place, the source's place in it, and the source.
fn projection_sources<'a>(
    model: &'a ModelDef,
    delivery: &'a Delivery,
) -> impl Iterator<Item = (usize, usize, &'a ProjectionSourceSpec)> {
    let consumers = model.consumers(delivery.source.origin());
    (consumers.projections.iter()).map(|&(p, s)| (p, s, &model.projections[p].sources[s]))
}

impl Inner {
    /// Hand events to the views, projections and policies of their sources,
    /// upstream's fan-out: each event to its views (in the order they were
    /// declared), then its projections, then its policies; what a view emits
    /// joins the end of the queue. History reaches views and projections,
    /// never policies. Views and projections are reads: they run here, as the
    /// event commits, and order nothing; a projection's batch that is not
    /// full waits as the run's [`Holding`] says.
    pub(super) fn deliver(&mut self, rt: &Run, queue: Vec<Delivery>) {
        let setup = &rt.setup;
        let model = &setup.model;
        if let Some(journal) = &mut self.journal {
            journal.deliveries.extend(queue.iter().cloned());
        }
        self.cascade(rt, queue, FoldMode::Live, |inner, delivery| {
            for (p, s, _) in projection_sources(model, delivery) {
                inner.project(rt, p, s, delivery);
            }
            if delivery.provenance.is_history() {
                return;
            }
            for &(p, s) in &model.consumers(delivery.source.origin()).policies {
                inner.react(rt, p, s, delivery);
            }
        });
        if setup.wiring.holding == Holding::Cascade {
            self.hand_over(rt);
        }
    }

    /// Hand each delivery of `queue` to the views of its source, folding in
    /// `mode`, then to `then` (its other consumers); what the views emit
    /// joins the end of the queue.
    fn cascade(
        &mut self,
        rt: &Run,
        queue: Vec<Delivery>,
        mode: FoldMode,
        mut then: impl FnMut(&mut Self, &Delivery),
    ) {
        const MAX_CASCADE_DELIVERIES: usize = 100_000;
        let mut emitted = Vec::new();
        let mut queue = VecDeque::from(queue);
        let mut steps = 0usize;
        while let Some(delivery) = queue.pop_front() {
            if steps == MAX_CASCADE_DELIVERIES {
                if mode == FoldMode::Live {
                    self.failures.push(super::Failure::Died {
                        task: "view cascade".to_string(),
                        defect: crate::Defect::new(format!(
                            "view emission cascade exceeded {MAX_CASCADE_DELIVERIES} deliveries without settling"
                        )),
                    });
                }
                break;
            }
            steps += 1;
            for &(v, s) in &rt.setup.model.consumers(delivery.source.origin()).views {
                self.fold(rt, (v, s), &delivery, mode, &mut emitted);
            }
            then(self, &delivery);
            queue.extend(emitted.drain(..));
        }
    }

    /// Rebuild every view by replaying the journal: each projection input
    /// the replay would hand over, as (projection, source, key, route, delivery).
    pub(super) fn replay(
        &mut self,
        rt: &Run,
    ) -> Vec<(usize, usize, String, Option<Name>, Delivery)> {
        let Some(deliveries) =
            self.journal.as_mut().map(|journal| std::mem::take(&mut journal.deliveries))
        else {
            return Vec::new();
        };
        self.views.clear();
        if let Some(folded) = &mut self.folded {
            folded.clear();
        }
        let mut candidates = Vec::new();
        for committed in &deliveries {
            let queue = vec![committed.clone()];
            self.cascade(rt, queue, FoldMode::Replay, |_, delivery| {
                for (p, s, source) in projection_sources(&rt.setup.model, delivery) {
                    for (key, routes) in projections::routes(rt, source, delivery) {
                        for route in routes {
                            candidates.push((p, s, key.clone(), route, delivery.clone()));
                        }
                    }
                }
            });
        }
        if let Some(journal) = &mut self.journal {
            journal.deliveries = deliveries;
        }
        candidates
    }
}
