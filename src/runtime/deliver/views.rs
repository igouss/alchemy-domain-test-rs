//! Delivery to views: a key folds the event, and what it emits is delivered
//! in turn.

use crate::dynamic::{FoldVal, Name, Origin, StreamRef, Val, ViewSourceSpec, ViewSpec};
use crate::runtime::{Failure, Inner, Resource};
use crate::telemetry::{
    Attributes, Counter, DomainAttribute, SpanExit, SpanKind, SpanName, SpanStart,
};
use crate::time::Timestamp;
use crate::vault::Unsealed;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::{Delivery, by_key};

/// Every key of every view, by the view's name.
pub(crate) type Views = BTreeMap<(Name, String), Val>;

/// One event a view key emitted, with the key's state after the fold that emitted it.
#[derive(Clone, Debug)]
pub struct EmissionVal {
    pub event: Val,
    pub state: Val,
}

/// Every event each view key emitted, in order.
pub(crate) type EmittedLog = BTreeMap<(Name, String), Vec<EmissionVal>>;

/// Whether a fold is the event's first, or a rewrite's replay of it: a
/// replay meets again what failed the story the first time, and says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FoldMode {
    Live,
    Replay,
}

/// One delivery folded into one key of a view: the view, the source it
/// comes from, the delivery, the key and the routes it takes there, and
/// whether this is the event's first fold or a replay.
struct KeyFold<'a> {
    view: &'a ViewSpec,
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
        at: usize,
        view: &ViewSpec,
        source: &ViewSourceSpec,
        delivery: &Delivery,
        mode: FoldMode,
    ) -> Vec<Delivery> {
        let mut out = Vec::new();
        // An event it does not fold passes it by.
        if !source.on.holds(delivery.event.tag()) {
            return out;
        }
        let Some(targets) = self.answered((source.keys)(&delivery.delivered())) else {
            return out;
        };
        let from_aggregate = matches!(delivery.source.origin(), Origin::Aggregate(_));
        for (key, routes) in by_key(targets) {
            let folded = (at, key.clone(), delivery.source.clone());
            if let Some(through) = delivery.rollup
                && self
                    .folded
                    .get(&folded)
                    .is_some_and(|first| *first <= through)
            {
                continue;
            }
            if from_aggregate {
                let first = self.folded.entry(folded).or_insert(delivery.seq);
                *first = (*first).min(delivery.seq);
            }
            self.access.write(Resource::Stream(StreamRef::view(
                view.name.clone(),
                key.clone(),
            )));
            // A live fold of what happens now is traced (upstream's `observe`):
            // neither history nor a rewrite's replay is.
            let traced =
                mode == FoldMode::Live && !delivery.history && self.telemetry.traces_views();
            let span = if traced {
                self.telemetry
                    .start(|| view_span(view, &key, delivery, self.now))
            } else {
                None
            };
            let fold = KeyFold {
                view,
                source,
                delivery,
                key: &key,
                routes,
                mode,
            };
            let result = self.fold_key(fold, &mut out);
            if traced {
                let now = Timestamp::from_millis(self.now);
                let died = result.err();
                if died.is_none() {
                    self.telemetry.count(Counter::Runs, || {
                        vec![
                            (DomainAttribute::Kind, "view".to_string()),
                            (DomainAttribute::Consumer, view.name.to_string()),
                            (DomainAttribute::Outcome, "ok".to_string()),
                        ]
                    });
                }
                self.telemetry.end(span.as_ref(), now, || match died {
                    None => SpanExit::Success,
                    Some(defect) => SpanExit::Defect(defect),
                });
            }
            if self.fault.is_some() {
                return out;
            }
        }
        out
    }

    /// Fold one delivery into one key, route by route, and queue what it
    /// emits in `out`: the defect it died with, if it did (an emission it
    /// does not declare or that holds a value still plain, or a host
    /// callback's fault).
    fn fold_key(&mut self, fold: KeyFold<'_>, out: &mut Vec<Delivery>) -> Result<(), String> {
        let KeyFold {
            view,
            source,
            delivery,
            key,
            routes,
            mode,
        } = fold;
        let mut emitted = 0;
        let mut died = Ok(());
        for route in routes {
            let folding = FoldVal {
                key,
                route: route.as_deref(),
                source: &delivery.source,
                event: &delivery.event,
                state: &delivery.state,
                seq: delivery.seq,
                at: delivery.at,
                command_id: &delivery.cause.command_id,
                correlation_id: &delivery.cause.correlation_id,
            };
            let slot = self
                .views
                .entry((view.name.clone(), key.to_string()))
                .or_insert_with(|| view.initial.clone().unwrap_or_else(|| self.unit.clone()));
            let before = slot.clone();
            let changed = (source.fold)(slot, &folding);
            let after = slot.clone();
            if let Err(fault) = changed {
                let defect = format!("a host callback failed: {fault}");
                self.fault(fault);
                return Err(defect);
            }
            let events = match (source.emit)(&folding, &before, &after) {
                Ok(events) => events,
                Err(fault) => {
                    let defect = format!("a host callback failed: {fault}");
                    self.fault(fault);
                    return Err(defect);
                }
            };
            for event in events {
                if !view.declares.holds(event.tag()) {
                    let failure = Failure::UndeclaredEmit {
                        view: view.name.clone(),
                        event: event.tag().to_string(),
                    };
                    died = Err(failure.to_string());
                    if mode == FoldMode::Live {
                        self.failures.push(failure);
                    }
                    continue;
                }
                // Stored sealed, or not at all (upstream's Kernel stores a view's events so).
                if let Err(unsealed) = Unsealed::check(std::slice::from_ref(&event)) {
                    let failure = Failure::UnsealedEmit(unsealed);
                    died = Err(failure.to_string());
                    if mode == FoldMode::Live {
                        self.failures.push(failure);
                    }
                    continue;
                }
                let log = self
                    .emitted
                    .entry((view.name.clone(), key.to_string()))
                    .or_default();
                log.push(EmissionVal {
                    event: event.clone(),
                    state: after.clone(),
                });
                let seq = log.len() as u64;
                emitted += 1;
                let source = StreamRef::view(view.name.clone(), key);
                out.push(Delivery {
                    id: Rc::new(delivery.id.emitted(&view.name, key, emitted)),
                    rollup: None,
                    stream: source.to_string().into(),
                    source,
                    seq,
                    at: delivery.at,
                    cause: delivery.cause.clone(),
                    history: delivery.history,
                    event,
                    state: after.clone(),
                });
            }
        }
        died
    }
}

/// How a view's fold of one delivery for one key starts (upstream's
/// `observe`, Kernel.ts): the commit's child, with the delivery's attributes.
fn view_span(view: &ViewSpec, key: &str, delivery: &Delivery, now: i64) -> SpanStart {
    let mut attributes: Attributes = vec![
        (DomainAttribute::View.into(), view.name.as_str().into()),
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
        at: Timestamp::from_millis(now),
    }
}
