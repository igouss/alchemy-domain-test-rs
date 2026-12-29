//! Compactions: a roll-up commits, what it replaces is archived and removed.

use crate::Defect;
use crate::Envelope;
use crate::block::{Name, StreamRef};
use crate::definition::BlockKind;
use crate::dynamic::{BatchVal, CompactionHandler, Fault, Key, Val};
use crate::rewrite::{CompactReceipt, CompactionLossy};
use crate::runtime::{Cause, Failure, Inner, Provenance, Resource, Run};
use crate::telemetry::{
    ActiveSpan, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart,
};

use super::{RewriteFailure, failed, faulted, listed};

const fn is_compaction_due(version: u64, compacted: u64, after_events: Option<u64>) -> bool {
    match after_events {
        Some(after) => version.saturating_sub(compacted) > after,
        None => false,
    }
}

const fn has_uncompacted_events(version: u64, compacted: u64) -> bool {
    compacted < version
}

impl Inner {
    /// Compact one instance with the compaction `key`: commit the roll-up,
    /// archive what it replaces and remove it. Nothing to compact (no events,
    /// or none since the last compaction) compacts nothing.
    ///
    /// In a client's span (upstream's `Domain.compact`, Model.ts), in `parent`.
    pub(crate) fn compact(
        &mut self,
        rt: &Run,
        stream: &StreamRef,
        key: &Key,
        parent: Option<&SpanContext>,
    ) -> Result<CompactReceipt, RewriteFailure<CompactionLossy>> {
        let aggregate = stream.origin().name();
        let id = stream.key();
        let telemetry = &rt.setup.telemetry;
        let span = telemetry.start(|| SpanStart {
            name: SpanName::Compact {
                aggregate: aggregate.clone(),
                compaction: key.name().clone(),
            },
            kind: SpanKind::Client,
            parent: parent.cloned(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Aggregate.into(), aggregate.to_cow().into()),
                (DomainAttribute::Id.into(), id.into()),
            ],
            at: rt.now(),
        });
        let compacted = self.compact_on(rt, stream, key, span.as_ref());
        telemetry.end(span.as_ref(), rt.now(), || failed(compacted.as_ref().err()));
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
        rt: &Run,
        aggregate: usize,
        id: &str,
        span: Option<&ActiveSpan>,
    ) {
        let Some(at) = self.index[aggregate].get(id).copied() else {
            return;
        };
        let setup = &rt.setup;
        let version = self.streams[at].version;
        let compacted = self.streams[at].compacted;
        let model = &setup.model;
        let of = &model.aggregates[aggregate].name;
        let due =
            (model.compactions.iter().zip(&setup.handlers.compactions)).find(|(spec, built)| {
                spec.listing.aggregate.name() == of
                    && is_compaction_due(version, compacted, built.after_events)
            });
        let Some((spec, _)) = due else {
            return;
        };
        let key = &spec.listing.block;
        let stream = self.streams[at].source.clone();
        match self.compact_on(rt, &stream, key, span) {
            // A roll-up that would lose state: upstream logs a warning, and the
            // instance keeps its events. A fault: the run halts with it already.
            Ok(_) | Err(RewriteFailure::Refused(_) | RewriteFailure::Faulted(_)) => {}
            Err(failure) => self.failures.push(Failure::Died {
                task: format!("compaction {key} of {of}/{id}"),
                defect: Defect::new(failure.to_string()),
            }),
        }
    }

    /// Compact as `compact` says, once what the run holds is handed over:
    /// the compaction's own handler may read what the projections wrote.
    fn compact_on(
        &mut self,
        rt: &Run,
        stream: &StreamRef,
        key: &Key,
        span: Option<&ActiveSpan>,
    ) -> Result<CompactReceipt, RewriteFailure<CompactionLossy>> {
        self.hand_over(rt);
        let aggregate = stream.origin().name();
        let id = stream.key();
        let setup = &rt.setup;
        let model = &setup.model;
        let listings = model.compactions.iter().map(|spec| &spec.listing);
        let (listed, a) = listed(model, BlockKind::Compaction, listings, aggregate, key)?;
        let spec = &model.compactions[listed].listing;
        let aggregate_spec = &model.aggregates[a];
        let handler = &*setup.handlers.compactions[listed].handler;
        let stream = StreamRef::aggregate(aggregate_spec.name.clone(), id);
        // An instance that never recorded anything has nothing to compact.
        let Some(at) = self.index[a].get(id).copied() else {
            return Ok(CompactReceipt { stream, version: 0, compacted: 0 });
        };
        let instance = &self.streams[at];
        let before = instance.version;
        if !has_uncompacted_events(before, instance.compacted) {
            return Ok(CompactReceipt { stream, version: before, compacted: 0 });
        }
        let state = instance.state.clone();
        let command_id = format!("compact:{key}:{before}");
        let now = rt.now();
        let events = match handler.rollup(&state, id, before) {
            Ok(events) => events,
            Err(fault) => return Err(faulted(rt, fault)),
        };
        // The roll-up is the aggregate's events, sealed, before anything folds it.
        aggregate_spec.stores(&events).map_err(RewriteFailure::Unstorable)?;
        let shown = self.streams[at].stream.clone();
        let fold = |mut state: Val| -> Result<Val, Fault> {
            for (event, seq) in events.iter().zip(before + 1..) {
                let envelope = Envelope::new(id, &shown, seq, now, &command_id, &command_id);
                (aggregate_spec.evolve)(&mut state, event, &envelope)?;
            }
            Ok(state)
        };
        // From nothing (what a consumer rebuilt after it folds).
        let lossless =
            fold(aggregate_spec.initial.clone()).map(|from_nothing| from_nothing == state);
        match lossless {
            Ok(true) => {}
            Ok(false) => {
                return Err(RewriteFailure::Refused(CompactionLossy {
                    stream,
                    compaction: key.name().clone(),
                }));
            }
            Err(fault) => return Err(faulted(rt, fault)),
        }
        let replaced = self.streams[at].events.len() as u64;
        self.archive(rt, handler, spec.block.name(), at, span)
            .map_err(|defect| RewriteFailure::Archive(spec.block.name().clone(), defect))?;
        // The roll-up is history, its own flow, in no span (upstream's `commitRollup`).
        // Fold the roll-up from initial state so lossless delta roll-ups reproduce `state`.
        self.streams[at].state = aggregate_spec.initial.clone();
        let rollup = Provenance::Rollup { replaces: before };
        self.record(rt, a, id, &events, &Cause::untraced(&command_id), rollup);
        let instance = &mut self.streams[at];
        instance.events.retain(|recorded| recorded.seq > before);
        instance.compacted = instance.version;
        let version = instance.version;
        rt.write_access(Resource::Stream(stream.clone()));
        Ok(CompactReceipt { stream, version, compacted: replaced })
    }

    /// Hand a compaction's `archive` the events of the instance at `at`
    /// it replaces, in a span of its own (upstream's `Domain.compaction`,
    /// Kernel.ts), in the compact span.
    fn archive(
        &self,
        rt: &Run,
        handler: &dyn CompactionHandler,
        compaction: &Name,
        at: usize,
        span: Option<&ActiveSpan>,
    ) -> Result<(), Defect> {
        let telemetry = &rt.setup.telemetry;
        let instance = &self.streams[at];
        let id = instance.id();
        let archiving = telemetry.start(|| SpanStart {
            name: SpanName::Compaction(compaction.clone()),
            kind: SpanKind::Internal,
            parent: span.map(|span| span.context().clone()),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Aggregate.into(), instance.source.name().into()),
                (DomainAttribute::Id.into(), id.into()),
                (DomainAttribute::Events.into(), instance.events.len().into()),
            ],
            at: rt.now(),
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
        telemetry.end(archiving.as_ref(), rt.now(), || match &archived {
            Ok(()) => SpanExit::Success,
            Err(defect) => SpanExit::Defect(defect.to_string()),
        });
        archived
    }
}
