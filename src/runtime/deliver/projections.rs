//! Delivery to projections: each input taken into its key's log in order,
//! and what a projection's handlers write applied to its streams.

use crate::Defect;
use crate::Timestamp;
use crate::block::Name;
use crate::dynamic::{EntryVal, ProjectionSourceSpec, ProjectionSpec, Val};
use crate::runtime::{Failure, Inner, Resource, Setup};
use crate::stream::{StreamWrites, Write};
use crate::vault::Unsealed;
use std::rc::Rc;

use super::{Delivery, DeliveryId, Row, by_key};

/// One input a projection was given; `projection` and `source` are places
/// in the model.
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
    pub position: u64,
    pub routes: Vec<RouteChange>,
    pub before: Delivery,
    pub after: Option<Delivery>,
}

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
        self.answered((source.keys)(&delivery.delivered())).map_or_else(Vec::new, by_key)
    }

    /// Take one delivery into a projection, upstream's `projectionInputs`:
    /// per key, a row of its input log (one position), an input per route.
    pub(super) fn project(&mut self, setup: &Setup, p: usize, s: usize, delivery: &Delivery) {
        let projection = &setup.model.projections[p];
        for (key, routes) in self.routes(&projection.sources[s], delivery) {
            if !self.give(setup, p, s, delivery, &key, routes) {
                return;
            }
        }
    }

    /// Take one delivery into a projection for one key, at the key's next
    /// position, each input logged for a rewrite to say what it changed:
    /// whether every batch handed over as it was taken was handled.
    pub(in crate::runtime) fn give(
        &mut self,
        setup: &Setup,
        p: usize,
        s: usize,
        delivery: &Delivery,
        key: &str,
        routes: Vec<Option<Name>>,
    ) -> bool {
        let position = self.next_position(p, key);
        if setup.model.keeps_journal() {
            self.inputs.extend(routes.iter().map(|route| Logged {
                projection: p,
                source: s,
                key: key.to_string(),
                route: route.clone(),
                position,
                delivery: delivery.clone(),
            }));
        }
        let delivery = delivery.clone();
        self.take_in(setup, p, key, Row::Input { source: s, position, routes, delivery })
    }

    /// Apply what a projection's handler wrote for the input `given` on
    /// `key`, in the order it wrote (upstream's `Stream.append` and
    /// `Stream.rewrite` write as they are called, in either handler): an
    /// entry appended for the input, after every entry the key has, or the
    /// events that take the place of those appended for it. A write to a
    /// stream the projection does not list in its `writes` fails the run
    /// (`ForeignAppend`), as does one that holds a value still plain
    /// (`UnsealedAppend`); what it wrote before stays.
    pub(super) fn apply_writes(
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
                let failure = Failure::ForeignAppend { task: label(), stream: stream.name.clone() };
                let defect = Defect::new(failure.to_string());
                self.failures.push(failure);
                return Err(defect);
            }
            if let Err(unsealed) = Unsealed::check(events) {
                let failure = Failure::UnsealedAppend { task: label(), unsealed };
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
            self.polling.access.write_with(|| Resource::Entries { stream, key: key.into() });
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
        let seq = self.entry_meta.with_default(stream, key, |meta| {
            meta.top += 1;
            meta.from.push(from.clone());
            meta.top
        });
        self.entries.with_default(stream, key, |entries| {
            entries.push(EntryVal { event, seq, at });
        });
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
        let Self { entries, entry_meta, .. } = self;
        entries.with_default(stream, key, |entries| {
            entry_meta.with_default(stream, key, |keyed| {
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
                    entries.push(EntryVal { event, seq: keyed.top, at });
                    keyed.from.push(from.clone());
                }
            });
        });
    }
}
