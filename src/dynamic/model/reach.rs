//! What a source emits, by tag (upstream's `outputTags`, Kernel.ts), and
//! which projections a rewrite reaches (upstream's `rewriteReach`): those
//! given an event it may change, from its aggregate or from a view built from
//! it. Each must follow that source's rewrites.

use crate::dynamic::{Origin, Tags};
use crate::model::ModelDef;
use std::collections::HashMap;

impl ModelDef {
    /// The tags of the events `origin` emits: an aggregate's declared
    /// events; a view's declared events, or else what it takes from its
    /// sources. A source the model lacks emits nothing (it is a problem of
    /// its own), and so does a view on its way round a cycle.
    pub(crate) fn emits(&self, origin: &Origin) -> Tags {
        self.emits_visiting(origin, &mut Vec::new())
    }

    fn emits_visiting<'a>(&'a self, origin: &'a Origin, visiting: &mut Vec<&'a Origin>) -> Tags {
        match origin {
            Origin::Aggregate(name) => self
                .aggregate(name)
                .map_or_else(Tags::none, |aggregate| aggregate.events.clone()),
            Origin::View(name) => {
                let Some(view) = self.view(name) else {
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
                    taken.or(&self
                        .emits_visiting(&source.origin, visiting)
                        .and(&source.on))
                });
                visiting.pop();
                taken
            }
        }
    }

    /// The projections the rewrite at `rewrite` reaches, each by the source
    /// it reaches it through: `(projection, source)`, in the model's order.
    pub(crate) fn reach(&self, rewrite: usize) -> Vec<(usize, usize)> {
        let spec = &self.rewrites[rewrite];
        let aggregate = Origin::Aggregate(spec.listing.aggregate.clone());
        // A rewrite that may delete the instance changes every event of it;
        // one with no `event` changes none.
        let changed = if spec.deletes.is_some() {
            self.emits(&aggregate)
        } else if spec.event.is_some() {
            spec.changes.and(&self.emits(&aggregate))
        } else {
            Tags::none()
        };
        // The tags of each source whose events the rewrite may change.
        let mut reached: HashMap<Origin, Tags> = HashMap::from([(aggregate, changed)]);
        let takes = |reached: &HashMap<Origin, Tags>, origin: &Origin, on: &Tags| {
            reached
                .get(origin)
                .is_some_and(|tags| !tags.and(on).is_empty())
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
                let emits = self.emits(&origin);
                reached.insert(origin, emits);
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
