//! Compactions: a roll-up commits, what it replaces is archived and removed.

use crate::aggregate::Envelope;
use crate::dynamic::{BatchVal, CompactionHandler, Fault, Key, Name, StreamRef, Val};
use crate::message::Defect;
use crate::rewrite::{Block, CompactReceipt, CompactionLossy};
use crate::runtime::{Cause, Failure, Inner, Provenance, Resource, RunTelemetry, Setup};
use crate::telemetry::{
    ActiveSpan, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart,
};
use std::rc::Rc;

use super::{RewriteFailure, failed, listed};

impl Inner {
    /// Compact one instance with the compaction `key` of the aggregate
    /// `aggregate`: commit the roll-up, archive what it
    /// replaces and remove it. Nothing to compact (no events, or none since
    /// the last compaction) compacts nothing.
    ///
    /// In a client's span (upstream's `Domain.compact`, Model.ts), in `parent`.
    pub(crate) fn compact(
        &mut self,
        setup: &Setup,
        aggregate: &str,
        key: &Key,
        id: &str,
        parent: Option<&SpanContext>,
    ) -> Result<CompactReceipt, RewriteFailure<CompactionLossy>> {
        let telemetry = &setup.telemetry;
        let span = telemetry.start(|| SpanStart {
            name: SpanName::Compact {
                aggregate: Name::new(aggregate),
                compaction: key.name.clone(),
            },
            kind: SpanKind::Client,
            parent: parent.cloned(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Aggregate.into(), aggregate.into()),
                (DomainAttribute::Id.into(), id.into()),
            ],
            at: self.now.into(),
        });
        let compacted = self.compact_on(setup, aggregate, key, id, span.as_ref());
        telemetry.end(span.as_ref(), self.now, || failed(compacted.as_ref().err()));
        compacted
    }

    /// Compact an instance of the aggregate at `aggregate` by itself, with
    /// the first of its compactions whose implementation says to once it
    /// holds more than so many events since it last compacted, and it does
    /// (upstream's `compactWhenDue`, InMemory.ts): after a commit. One that
    /// would lose state compacts nothing; one that fails leaves the events,
    /// and is a failure of the run.
    pub(crate) fn compact_when_due(
        &mut self,
        setup: &Setup,
        aggregate: usize,
        id: &str,
        span: Option<&ActiveSpan>,
    ) {
        let Some(at) = self.index[aggregate].get(id).copied() else {
            return;
        };
        let since = self.streams[at].version - self.streams[at].compacted;
        let model = &setup.model;
        let of = &model.aggregates[aggregate].name;
        let due =
            (model.compactions.iter().zip(&setup.handlers.compact_after)).find(|(spec, after)| {
                spec.listing.aggregate == *of && after.is_some_and(|after| since > after)
            });
        let Some((spec, _)) = due else {
            return;
        };
        let key = Key::of_spec(&spec.listing.name, spec.listing.ty);
        match self.compact_on(setup, of, &key, id, span) {
            // A roll-up that would lose state: upstream logs a warning, and the
            // instance keeps its events. A fault: the run halts with it already.
            Ok(_) | Err(RewriteFailure::Refused(_) | RewriteFailure::Faulted(_)) => {}
            Err(failure) => self.failures.push(Failure::Died {
                task: format!("compaction {key} of {of}/{id}"),
                defect: Defect::new(failure.to_string()),
            }),
        }
    }

    /// Run a compaction, in its span: see [`compact`](Self::compact).
    fn compact_on(
        &mut self,
        setup: &Setup,
        aggregate: &str,
        key: &Key,
        id: &str,
        span: Option<&ActiveSpan>,
    ) -> Result<CompactReceipt, RewriteFailure<CompactionLossy>> {
        let model = &setup.model;
        let listings = model.compactions.iter().map(|spec| &spec.listing);
        let (listed, a) = listed(model, Block::Compaction, listings, aggregate, key)?;
        let spec = &model.compactions[listed].listing;
        let aggregate_spec = &model.aggregates[a];
        let handler = &setup.handlers.compactions[listed];
        let stream = StreamRef::aggregate(aggregate_spec.name.clone(), id);
        // An instance that never recorded anything has nothing to compact.
        let Some(at) = self.index[a].get(id).copied() else {
            return Ok(CompactReceipt {
                stream,
                version: 0,
                compacted: 0,
            });
        };
        let instance = &self.streams[at];
        let before = instance.version;
        if before == 0 || instance.compacted == before {
            return Ok(CompactReceipt {
                stream,
                version: before,
                compacted: 0,
            });
        }
        let state = instance.state.clone();
        let command_id = format!("compact:{key}:{before}");
        let now = self.now;
        let events = match handler.rollup(&state, id, before) {
            Ok(events) => events,
            Err(fault) => return Err(self.faulted(fault)),
        };
        // The roll-up is the aggregate's events, sealed, before anything folds it.
        aggregate_spec
            .stores(&events)
            .map_err(RewriteFailure::Unstorable)?;
        let shown = self.streams[at].stream.clone();
        let fold = |mut state: Val| -> Result<Val, Fault> {
            for (event, seq) in events.iter().zip(before + 1..) {
                let envelope = Envelope::new(id, &shown, seq, now.into(), &command_id, &command_id);
                (aggregate_spec.evolve)(&mut state, event, &envelope)?;
            }
            Ok(state)
        };
        // From nothing (what a consumer rebuilt after it folds), and on the instance.
        let lossless = fold(aggregate_spec.initial.clone())
            .and_then(|from_nothing| Ok(from_nothing == state && fold(state.clone())? == state));
        match lossless {
            Ok(true) => {}
            Ok(false) => {
                return Err(RewriteFailure::Refused(CompactionLossy {
                    aggregate: aggregate.to_string(),
                    id: id.to_string(),
                    compaction: key.name.to_string(),
                }));
            }
            Err(fault) => return Err(self.faulted(fault)),
        }
        let replaced = self.streams[at].events.len() as u64;
        self.archive(&setup.telemetry, handler, &spec.name, at, span)
            .map_err(|defect| RewriteFailure::Archive(spec.name.clone(), defect))?;
        // The roll-up is history, its own flow, in no span (upstream's `commitRollup`).
        let rollup = Provenance::Rollup { replaces: before };
        self.record(setup, a, id, events, &Cause::untraced(&command_id), rollup);
        let instance = &mut self.streams[at];
        instance.events.retain(|recorded| recorded.seq > before);
        instance.compacted = instance.version;
        let version = instance.version;
        self.polling.access.write(Resource::Stream(stream.clone()));
        Ok(CompactReceipt {
            stream,
            version,
            compacted: replaced,
        })
    }

    /// Hand a compaction's `archive` the events of the instance at `at`
    /// it replaces, in a span of its own (upstream's `Domain.compaction`,
    /// Kernel.ts), in the compact span.
    fn archive(
        &self,
        telemetry: &RunTelemetry,
        handler: &Rc<dyn CompactionHandler>,
        compaction: &Name,
        at: usize,
        span: Option<&ActiveSpan>,
    ) -> Result<(), Defect> {
        let instance = &self.streams[at];
        let id = instance.id();
        let archiving = telemetry.start(|| SpanStart {
            name: SpanName::Compaction(compaction.clone()),
            kind: SpanKind::Internal,
            parent: span.map(|span| span.context().clone()),
            links: Vec::new(),
            attributes: vec![
                (
                    DomainAttribute::Aggregate.into(),
                    instance.source.name().into(),
                ),
                (DomainAttribute::Id.into(), id.into()),
                (DomainAttribute::Events.into(), instance.events.len().into()),
            ],
            at: self.now.into(),
        });
        let batch = BatchVal {
            id,
            stream: &instance.stream,
            events: instance
                .events
                .iter()
                .map(|recorded| (&recorded.event, recorded.envelope(id, &instance.stream)))
                .collect(),
        };
        let archived = handler.archive(&batch);
        telemetry.end(archiving.as_ref(), self.now, || match &archived {
            Ok(()) => SpanExit::Success,
            Err(defect) => SpanExit::Defect(defect.to_string()),
        });
        archived
    }
}
