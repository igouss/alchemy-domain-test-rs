//! Compactions: a roll-up commits, what it replaces is archived and removed.

use crate::aggregate::Envelope;
use crate::dynamic::{BatchVal, CompactionHandler, Fault, Key, Name, StreamRef, Val};
use crate::message::Defect;
use crate::rewrite::{Block, CompactReceipt, CompactionLossy, Unlisted};
use crate::runtime::{Cause, Failure, Inner, Resource};
use crate::telemetry::{
    ActiveSpan, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart,
};
use crate::time::Timestamp;
use std::rc::Rc;

use super::{RewriteFailure, failed};

impl Inner {
    /// Compact one instance with the compaction named `name` (found by
    /// `key`) of the aggregate `aggregate`: commit the roll-up, archive what it
    /// replaces and remove it. Nothing to compact (no events, or none since
    /// the last compaction) compacts nothing.
    ///
    /// In a client's span (upstream's `Domain.compact`, Model.ts), in `parent`.
    pub(crate) fn compact(
        &mut self,
        aggregate: &str,
        name: &str,
        key: &Key,
        id: &str,
        parent: Option<&SpanContext>,
    ) -> Result<CompactReceipt, RewriteFailure<CompactionLossy>> {
        let telemetry = self.telemetry.clone();
        let span = telemetry.start(|| SpanStart {
            name: SpanName::Compact {
                aggregate: Name::new(aggregate),
                compaction: Name::new(name),
            },
            kind: SpanKind::Client,
            parent: parent.cloned(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Aggregate.into(), aggregate.into()),
                (DomainAttribute::Id.into(), id.into()),
            ],
            at: Timestamp::from_millis(self.now),
        });
        let compacted = self.compact_on(aggregate, name, key, id, span.as_ref());
        let now = Timestamp::from_millis(self.now);
        telemetry.end(span.as_ref(), now, || failed(compacted.as_ref().err()));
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
        aggregate: usize,
        id: &str,
        span: Option<&ActiveSpan>,
    ) {
        let Some(at) = self.index[aggregate].get(id).copied() else {
            return;
        };
        let since = self.streams[at].version - self.streams[at].compacted;
        let model = self.model.clone();
        let of = &model.aggregates[aggregate].name;
        let due =
            (model.compactions.iter().zip(&self.handlers.compact_after)).find(|(spec, after)| {
                spec.aggregate == *of && after.is_some_and(|after| since > after)
            });
        let Some((spec, _)) = due else {
            return;
        };
        let key = Key::of_spec(&spec.name, spec.ty);
        match self.compact_on(of, &spec.name, &key, id, span) {
            // A roll-up that would lose state: upstream logs a warning, and the
            // instance keeps its events. A fault: the run halts with it already.
            Ok(_) | Err(RewriteFailure::Refused(_) | RewriteFailure::Faulted(_)) => {}
            Err(failure) => self.failures.push(Failure::Died {
                task: format!("compaction {} of {of}/{id}", spec.name),
                defect: Defect::new(failure.to_string()),
            }),
        }
    }

    /// Run a compaction, in its span: see [`compact`](Self::compact).
    fn compact_on(
        &mut self,
        aggregate: &str,
        name: &str,
        key: &Key,
        id: &str,
        span: Option<&ActiveSpan>,
    ) -> Result<CompactReceipt, RewriteFailure<CompactionLossy>> {
        let model = self.model.clone();
        let unlisted = || {
            RewriteFailure::Unlisted(Unlisted {
                model: model.name.clone(),
                block: Block::Compaction,
                name: name.to_string(),
                aggregate: aggregate.to_string(),
            })
        };
        let Some(listed) = model.compactions.iter().position(|listed| {
            listed.name == name
                && listed.aggregate == aggregate
                && key.finds(&listed.name, listed.ty)
        }) else {
            return Err(unlisted());
        };
        let spec = &model.compactions[listed];
        let Ok(a) = model.aggregate_of(
            &spec.aggregate,
            &Key::of_spec(&spec.aggregate, spec.aggregate_ty),
        ) else {
            return Err(unlisted());
        };
        let aggregate_spec = &model.aggregates[a];
        let handler = self.handlers.compactions[listed].clone();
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
        let command_id = format!("compact:{name}:{before}");
        let now = Timestamp::from_millis(self.now);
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
                let envelope = Envelope::new(id, &shown, seq, now, &command_id, &command_id);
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
                    compaction: name.to_string(),
                }));
            }
            Err(fault) => return Err(self.faulted(fault)),
        }
        let replaced = self.streams[at].events.len() as u64;
        self.archive(&handler, &spec.name, at, span, now)
            .map_err(|defect| RewriteFailure::Archive(spec.name.clone(), defect))?;
        // The roll-up is history, its own flow, in no span (upstream's `commitRollup`).
        self.record(
            a,
            id,
            events,
            &Cause::untraced(&command_id),
            true,
            Some(before),
        );
        let instance = &mut self.streams[at];
        instance.events.retain(|recorded| recorded.seq > before);
        instance.compacted = instance.version;
        let version = instance.version;
        self.access.write(Resource::Stream(stream.clone()));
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
        handler: &Rc<dyn CompactionHandler>,
        compaction: &Name,
        at: usize,
        span: Option<&ActiveSpan>,
        now: Timestamp,
    ) -> Result<(), Defect> {
        let instance = &self.streams[at];
        let id = instance.id();
        let archiving = self.telemetry.start(|| SpanStart {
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
            at: now,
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
        self.telemetry
            .end(archiving.as_ref(), now, || match &archived {
                Ok(()) => SpanExit::Success,
                Err(defect) => SpanExit::Defect(defect.to_string()),
            });
        archived
    }
}
