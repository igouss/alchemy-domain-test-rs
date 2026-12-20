//! Delivery to views: a key folds the event, and what it emits is delivered
//! in turn.

use crate::block::{Name, Origin, StreamRef};
use crate::dynamic::{FoldVal, Val, ViewDef, ViewSourceSpec};
use crate::runtime::{ConsumerKind, Failure, Inner, MetricOutcome, Resource, Run};
use crate::telemetry::{
    Attributes, Counter, DomainAttribute, SpanExit, SpanKind, SpanName, SpanStart,
};
use crate::vault::Unsealed;
use crate::{Defect, Timestamp};
use std::collections::hash_map::Entry;
use std::rc::Rc;

use super::{Delivery, Provenance, by_key};

/// One event a view key emitted, with the key's state after the fold that emitted it.
#[derive(Clone, Debug)]
pub(crate) struct EmissionVal {
    pub(crate) event: Val,
    pub(crate) state: Val,
}

/// Consolidated runtime state for one key of a view: its current state,
/// how many deliveries it folded, and every event it emitted in order.
pub(crate) struct ViewKeyState {
    pub state: Val,
    pub folds: u64,
    pub emitted: Vec<EmissionVal>,
}

/// Whether a fold is the event's first, or a rewrite's replay of it: a
/// replay meets again what failed the story the first time, and says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FoldMode {
    Live,
    Replay,
}

struct KeyFold<'a> {
    view: &'a ViewDef,
    source: &'a ViewSourceSpec,
    delivery: &'a Delivery,
    key: &'a str,
    routes: Vec<Option<Name>>,
    mode: FoldMode,
}

impl Inner {
    /// Fold one delivery into every key (and route) it goes to, upstream's
    /// `applyBatch`: per route, the state before, the fold, then what it
    /// emits. A key that folded any event a compaction's roll-up replaces
    /// never folds the roll-up (InMemory.ts). The deliveries of what it emitted.
    pub(super) fn fold(
        &mut self,
        rt: &Run,
        (at, s): (usize, usize),
        delivery: &Delivery,
        mode: FoldMode,
        out: &mut Vec<Delivery>,
    ) {
        let setup = &rt.setup;
        let view = &setup.model.views[at];
        let source = &view.sources[s];
        if !source.on.holds(delivery.event.tag()) {
            return;
        }
        let Some(targets) = rt.answered((source.keys)(&delivery.delivered())) else {
            return;
        };
        let is_aggregate = matches!(delivery.source.origin(), Origin::Aggregate(_));
        for (key, routes) in by_key(targets) {
            if is_aggregate && let Some(folded) = &mut self.folded {
                match folded.entry((at, delivery.source.clone(), key.clone())) {
                    Entry::Occupied(mut entry) => {
                        let first = entry.get_mut();
                        if let Provenance::Rollup { replaces } = delivery.provenance
                            && *first <= replaces
                        {
                            continue;
                        }
                        *first = (*first).min(delivery.seq);
                    }
                    Entry::Vacant(entry) => {
                        entry.insert(delivery.seq);
                    }
                }
            }
            rt.write_access_with(|| Resource::Stream(StreamRef::view(view.name.clone(), &key)));
            // A live fold of what happens now is traced (upstream's `observe`):
            // neither history nor a rewrite's replay is.
            let traced = mode == FoldMode::Live
                && !delivery.provenance.is_history()
                && setup.telemetry.traces_views();
            let span = if traced {
                setup.telemetry.start(|| view_span(view, &key, delivery, rt.now()))
            } else {
                None
            };
            let fold = KeyFold { view, source, delivery, key: &key, routes, mode };
            let result = self.fold_key(rt, fold, out);
            if traced {
                let died = result.err();
                if died.is_none() {
                    setup.telemetry.count(Counter::Runs, || {
                        vec![
                            (DomainAttribute::Kind, ConsumerKind::View.as_cow()),
                            (DomainAttribute::Consumer, view.name.to_cow()),
                            (DomainAttribute::Outcome, MetricOutcome::Ok.as_cow()),
                        ]
                    });
                }
                setup.telemetry.end(span.as_ref(), rt.now(), || match died {
                    None => SpanExit::Success,
                    Some(defect) => SpanExit::Defect(defect.to_string()),
                });
            }
            if rt.has_fault() {
                return;
            }
        }
    }

    /// Fold one delivery into one key, route by route, and queue what it
    /// emits in `out`: the defect it died with, if it did (an emission it
    /// does not declare or that holds a value still plain, or a host
    /// callback's fault).
    fn fold_key(
        &mut self,
        rt: &Run,
        fold: KeyFold<'_>,
        out: &mut Vec<Delivery>,
    ) -> Result<(), Defect> {
        let unit = &rt.setup.unit;
        let KeyFold { view, source, delivery, key, routes, mode } = fold;
        let Self { views, failures, .. } = self;
        views.with_mut(
            &view.name,
            key,
            || ViewKeyState {
                state: view.initial.clone().unwrap_or_else(|| unit.clone()),
                folds: 0,
                emitted: Vec::new(),
            },
            |slot| {
                slot.folds += 1;
                let position = slot.folds;
                let mut emitted = 0;
                let mut died = Ok(());
                for route in routes {
                    let folding = FoldVal {
                        key,
                        route: route.as_deref(),
                        source: &delivery.source,
                        event: &delivery.event,
                        state: &delivery.state,
                        envelope: delivery.envelope(),
                        position,
                    };
                    let before = slot.state.clone();
                    if let Err(fault) = (source.fold)(&mut slot.state, &folding) {
                        let defect = fault.defect();
                        rt.fault(fault);
                        return Err(defect);
                    }
                    let after = slot.state.clone();
                    let events = match (source.emit)(&folding, &before, &after) {
                        Ok(events) => events,
                        Err(fault) => {
                            let defect = fault.defect();
                            rt.fault(fault);
                            return Err(defect);
                        }
                    };
                    for event in events {
                        if !view.declares.holds(event.tag()) {
                            let failure = Failure::UndeclaredEmit {
                                view: view.name.clone(),
                                event: event.tag().to_string(),
                            };
                            died = Err(Defect::new(failure.to_string()));
                            if mode == FoldMode::Live {
                                failures.push(failure);
                            }
                            continue;
                        }
                        // Stored sealed, or not at all (upstream's Kernel stores a view's events so).
                        if let Err(unsealed) = Unsealed::check(std::slice::from_ref(&event)) {
                            let failure = Failure::UnsealedEmit(unsealed);
                            died = Err(Defect::new(failure.to_string()));
                            if mode == FoldMode::Live {
                                failures.push(failure);
                            }
                            continue;
                        }
                        slot.emitted
                            .push(EmissionVal { event: event.clone(), state: after.clone() });
                        let seq = slot.emitted.len() as u64;
                        emitted += 1;
                        let source = StreamRef::view(view.name.clone(), key);
                        out.push(Delivery {
                            id: Rc::new(delivery.id.emitted(&view.name, key, emitted)),
                            provenance: delivery.provenance.emitted(),
                            stream: source.to_string().into(),
                            source,
                            seq,
                            at: delivery.at,
                            cause: delivery.cause.clone(),
                            event,
                            state: after.clone(),
                        });
                    }
                }
                died
            },
        )
    }
}

/// How a view's fold of one delivery for one key starts (upstream's
/// `observe`, Kernel.ts): the commit's child, with the delivery's attributes.
fn view_span(view: &ViewDef, key: &str, delivery: &Delivery, now: Timestamp) -> SpanStart {
    let mut attributes: Attributes = vec![
        (DomainAttribute::View.into(), view.name.to_cow().into()),
        (DomainAttribute::Key.into(), key.into()),
        (DomainAttribute::Batch.into(), 1_i64.into()),
    ];
    attributes.extend(delivery.attributes());
    SpanStart {
        name: SpanName::View(view.name.clone()),
        kind: SpanKind::Consumer,
        parent: delivery.cause.trace.clone(),
        links: Vec::new(),
        attributes,
        at: now,
    }
}
