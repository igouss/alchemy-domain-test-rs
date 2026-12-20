//! What a source emits, by tag (upstream's `outputTags`, Kernel.ts), and
//! which projections a rewrite reaches (upstream's `rewriteReach`): those
//! given an event it may change, from its aggregate or from a view built from
//! it. Each must follow that source's rewrites.

use crate::block::Origin;
use crate::dynamic::{AggregateSpec, Tags, ViewDef};
use crate::model::ModelDef;
use std::collections::HashMap;

/// The tags of the events `origin` emits: an aggregate's declared
/// events; a view's declared events, or else what it takes from its
/// sources. A source the model lacks emits nothing (it is a problem of
/// its own), and so does a view on its way round a cycle.
pub(super) fn emits(aggregates: &[AggregateSpec], views: &[ViewDef], origin: &Origin) -> Tags {
    emits_visiting(aggregates, views, origin, &mut Vec::new())
}

fn emits_visiting<'a>(
    aggregates: &[AggregateSpec],
    views: &'a [ViewDef],
    origin: &'a Origin,
    visiting: &mut Vec<&'a Origin>,
) -> Tags {
    match origin {
        Origin::Aggregate(name) => aggregates
            .iter()
            .find(|aggregate| aggregate.name == *name)
            .map_or_else(Tags::none, |aggregate| aggregate.events.clone()),
        Origin::View(name) => {
            let Some(view) = views.iter().find(|view| view.name == *name) else {
                return Tags::none();
            };
            if view.declares.listed().is_some() {
                return view.declares.clone();
            }
            if visiting.contains(&origin) {
                return Tags::none();
            }
            visiting.push(origin);
            let taken = view.sources.iter().fold(Tags::none(), |taken, source| {
                taken
                    .or(&emits_visiting(aggregates, views, &source.origin, visiting)
                        .and(&source.on))
            });
            visiting.pop();
            taken
        }
    }
}

impl ModelDef {
    /// The projections the rewrite at `rewrite` reaches, each by the source
    /// it reaches it through: `(projection, source)`, in the model's order.
    pub(crate) fn reach(&self, rewrite: usize) -> Vec<(usize, usize)> {
        let spec = &self.rewrites[rewrite];
        let aggregate = Origin::Aggregate(spec.listing.aggregate.name().clone());
        // A rewrite that may delete the instance changes every event of it;
        // one with no `event` changes none.
        let changed = if spec.deletes.is_some() {
            emits(&self.aggregates, &self.views, &aggregate)
        } else if let Some(event) = &spec.event {
            event.changes.and(&emits(&self.aggregates, &self.views, &aggregate))
        } else {
            Tags::none()
        };
        // The tags of each source whose events the rewrite may change.
        let mut reached: HashMap<Origin, Tags> = HashMap::from([(aggregate, changed)]);
        let takes = |reached: &HashMap<Origin, Tags>, origin: &Origin, on: &Tags| {
            reached.get(origin).is_some_and(|tags| !tags.and(on).is_empty())
        };
        let mut grew = true;
        while grew {
            grew = false;
            for view in &self.views {
                let origin = Origin::View(view.name.clone());
                if reached.contains_key(&origin)
                    || !view
                        .sources
                        .iter()
                        .any(|source| takes(&reached, &source.origin, &source.on))
                {
                    continue;
                }
                // A view's state rides on every entry, so any of them may change.
                let emitted = emits(&self.aggregates, &self.views, &origin);
                reached.insert(origin, emitted);
                grew = true;
            }
        }
        let mut reach = Vec::new();
        for (p, projection) in self.projections.iter().enumerate() {
            for (s, source) in projection.sources.iter().enumerate() {
                if takes(&reached, &source.origin, &source.on) {
                    reach.push((p, s));
                }
            }
        }
        reach
    }
}
