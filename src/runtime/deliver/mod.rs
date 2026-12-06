//! Deliveries: each committed or emitted event on its way to the views,
//! projections and policies of its source (upstream's fan-out), and the
//! replay a rewrite runs to rebuild the views.

mod policies;
mod projections;
mod views;

use super::{Cause, Inner};
use crate::aggregate::Envelope;
use crate::dynamic::{DeliveryVal, Fault, Name, StreamRef, Val};
use crate::model::ModelDef;
use crate::telemetry::{Attributes, DomainAttribute};
use crate::time::Timestamp;
use crate::view::To;
use std::rc::Rc;

pub(crate) use projections::{Logged, Revision, RouteChange};
pub use views::EmissionVal;
pub(crate) use views::{EmittedLog, FoldMode, Views};

/// An event on its way to the views, projections and policies of its
/// source: an aggregate's committed event, or a view's emitted one.
#[derive(Clone)]
pub(crate) struct Delivery {
    /// Names the event wherever it is replayed.
    pub id: Rc<DeliveryId>,
    /// For a compaction's roll-up: the last `seq` it replaces. A view key
    /// that folded any of those never folds it.
    pub rollup: Option<u64>,
    /// The instance (or the view key) it came from.
    pub source: StreamRef,
    /// The source's stream, `Aggregate/id` or `View/key`, as labels and envelopes show it.
    pub stream: Rc<str>,
    pub seq: u64,
    pub at: Timestamp,
    /// What recorded the event (or the one a view emitted it for): the
    /// command, its flow, and the span it was decided in.
    pub cause: Rc<Cause>,
    /// History (a `given` step's events, a compaction's roll-up, and what
    /// views emit for them): it reaches views and projections, never
    /// policies, and a view's fold of it is not traced (upstream's `history`).
    pub history: bool,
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
            seq: self.seq,
            at: self.at,
            command_id: &self.cause.command_id,
            correlation_id: &self.cause.correlation_id,
        }
    }

    /// What a reaction to it is annotated with (upstream's `deliveryAttributes`, Kernel.ts).
    fn attributes(&self) -> Attributes {
        vec![
            (DomainAttribute::Source.into(), (*self.stream).into()),
            (DomainAttribute::Seq.into(), self.seq.into()),
            (DomainAttribute::Event.into(), self.event.tag().into()),
            (
                DomainAttribute::CommandId.into(),
                self.cause.command_id.as_str().into(),
            ),
            (
                DomainAttribute::CorrelationId.into(),
                self.cause.correlation_id.as_str().into(),
            ),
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
}

/// Names a delivered event wherever the journal is replayed: the committed
/// event it comes from, and for an emitted one, each view key that emitted
/// it on the way there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DeliveryId {
    /// The committed event's stream, `Aggregate/id`.
    pub stream: Rc<str>,
    /// The committed event's seq on it.
    pub seq: u64,
    /// For an emitted event: each view and key that emitted it, and which of
    /// that key's emissions for the delivery before it it was (from 1).
    pub emitted: Vec<(Name, String, u64)>,
}

impl DeliveryId {
    /// A committed event's.
    pub fn committed(stream: Rc<str>, seq: u64) -> Self {
        DeliveryId {
            stream,
            seq,
            emitted: Vec::new(),
        }
    }

    /// The `n`th event a view key emitted for this delivery.
    #[must_use]
    pub fn emitted(&self, view: &Name, key: &str, n: u64) -> Self {
        let mut emitted = self.emitted.clone();
        emitted.push((view.clone(), key.to_string(), n));
        DeliveryId {
            stream: self.stream.clone(),
            seq: self.seq,
            emitted,
        }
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
pub(crate) fn keyed(key: &str, route: Option<&str>, source_id: &str) -> String {
    match route {
        Some(route) => format!(" [{key} via {route}]"),
        None if key != source_id => format!(" [{key}]"),
        None => String::new(),
    }
}

impl Inner {
    /// Note a host callback's fault: the first one halts the run at its next
    /// check point, and the callback's answer is taken as nothing.
    pub(crate) fn fault(&mut self, fault: Fault) {
        if self.fault.is_none() {
            self.fault = Some(fault);
        }
    }

    /// What a host callback answered, or nothing once it faulted.
    fn answered<T>(&mut self, answer: Result<T, Fault>) -> Option<T> {
        answer.map_err(|fault| self.fault(fault)).ok()
    }

    /// Hand events to the views, projections and policies of their sources,
    /// upstream's fan-out: each event to its views (in the order they were
    /// declared), then its projections, then its policies; what a view emits
    /// joins the end of the queue. History reaches views and projections,
    /// never policies. Views and projections are reads: they run here, as the
    /// event commits, and order nothing.
    pub(super) fn deliver(&mut self, mut queue: Vec<Delivery>) {
        let model = self.model.clone();
        self.journal.extend(queue.iter().cloned());
        let mut next = 0;
        while next < queue.len() {
            let emitted = self.consume(&model, &queue[next]);
            queue.extend(emitted);
            next += 1;
        }
    }

    /// Hand one delivery to every consumer of its source: what its views emitted.
    fn consume(&mut self, model: &ModelDef, delivery: &Delivery) -> Vec<Delivery> {
        let origin = delivery.source.origin();
        let mut emitted = Vec::new();
        for (v, view) in model.views.iter().enumerate() {
            for source in view
                .sources
                .iter()
                .filter(|source| source.origin == *origin)
            {
                emitted.extend(self.fold(v, view, source, delivery, FoldMode::Live));
            }
        }
        for (p, projection) in model.projections.iter().enumerate() {
            for (s, _) in projection
                .sources
                .iter()
                .enumerate()
                .filter(|(_, source)| source.origin == *origin)
            {
                self.project(model, p, s, delivery);
            }
        }
        if !delivery.history {
            for (p, policy) in model.policies.iter().enumerate() {
                for (s, _) in policy
                    .sources
                    .iter()
                    .enumerate()
                    .filter(|(_, source)| source.origin == *origin)
                {
                    self.react(model, p, s, delivery);
                }
            }
        }
        emitted
    }

    /// Rebuild every view by replaying the journal: each projection input
    /// the replay would hand over, as (projection, source, key, route, delivery).
    pub(super) fn replay(&mut self) -> Vec<(usize, usize, String, Option<Name>, Delivery)> {
        let model = self.model.clone();
        let journal = std::mem::take(&mut self.journal);
        self.views.clear();
        self.emitted.clear();
        self.folded.clear();
        let mut candidates = Vec::new();
        for committed in &journal {
            let mut queue = vec![committed.clone()];
            let mut next = 0;
            while next < queue.len() {
                let delivery = queue[next].clone();
                let origin = delivery.source.origin();
                for (v, view) in model.views.iter().enumerate() {
                    for source in view
                        .sources
                        .iter()
                        .filter(|source| source.origin == *origin)
                    {
                        let emitted = self.fold(v, view, source, &delivery, FoldMode::Replay);
                        queue.extend(emitted);
                    }
                }
                for (p, projection) in model.projections.iter().enumerate() {
                    for (s, source) in projection.sources.iter().enumerate() {
                        if source.origin != *origin {
                            continue;
                        }
                        for (key, routes) in self.routes(source, &delivery) {
                            for route in routes {
                                candidates.push((p, s, key.clone(), route, delivery.clone()));
                            }
                        }
                    }
                }
                next += 1;
            }
        }
        self.journal = journal;
        candidates
    }
}
