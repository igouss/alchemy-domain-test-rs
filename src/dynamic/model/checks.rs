//! The checks of the whole model, once every block is hosted: what a block
//! names that is not the model's, names two blocks share, and cycles of views.

use crate::definition::{Consumer, DefinitionProblem, MissingSource, OnAggregate};
use crate::dynamic::{Key, Name, Origin, Wait};
use crate::model::ModelDef;
use std::any::TypeId;
use std::collections::BTreeSet;

/// The checks of the whole model, once every block is hosted.
impl ModelDef {
    /// Each name two of the blocks the model calls by name share (upstream's
    /// `DuplicateName`, Kernel.ts): a view named like an aggregate (their
    /// streams, `name/id`, would be one), a stream named like either, and a
    /// query named like any of them or like an aggregate's command (a query
    /// is called beside them). Two blocks of one kind are each kind's own check.
    pub(super) fn shared_names(&self) -> Vec<DefinitionProblem> {
        let mut problems = Vec::new();
        let mut shared =
            |name: &Name| problems.push(DefinitionProblem::DuplicateName { name: name.clone() });
        let source = |name: &Name| self.aggregate(name).is_some() || self.view(name).is_some();
        for view in self
            .views
            .iter()
            .filter(|view| self.aggregate(&view.name).is_some())
        {
            shared(&view.name);
        }
        for stream in self.streams.iter().filter(|stream| source(&stream.name)) {
            shared(&stream.name);
        }
        let command = |name: &Name| {
            self.aggregates.iter().any(|aggregate| {
                aggregate
                    .commands
                    .iter()
                    .any(|command| command.name == *name)
            })
        };
        let stream = |name: &Name| self.streams.iter().any(|stream| stream.name == *name);
        for query in &self.queries {
            if source(&query.name) || stream(&query.name) || command(&query.name) {
                shared(&query.name);
            }
        }
        problems
    }

    /// Each event a policy or a projection takes by tag that none of its
    /// sources emits (upstream's `NoEmitter`; see [`emits`](ModelDef::emits)).
    pub(super) fn no_emitters(&self) -> Vec<DefinitionProblem> {
        // A source the model lacks is a problem of its own: it emits anything.
        let emits = |origin: &Origin| {
            let held = match origin {
                Origin::Aggregate(name) => self.aggregate(name).is_some(),
                Origin::View(name) => self.view(name).is_some(),
            };
            held.then(|| self.emits(origin))
        };
        let policies = self.policies.iter().map(|policy| {
            let sources = policy
                .sources
                .iter()
                .map(|source| (&source.origin, &source.on));
            (
                Consumer::Policy(policy.name.clone()),
                sources.collect::<Vec<_>>(),
            )
        });
        let projections = self.projections.iter().map(|projection| {
            let sources = projection
                .sources
                .iter()
                .map(|source| (&source.origin, &source.on));
            (
                Consumer::Projection(projection.name.clone()),
                sources.collect::<Vec<_>>(),
            )
        });
        let mut problems = Vec::new();
        for (consumer, sources) in policies.chain(projections) {
            let taken: BTreeSet<&Name> = sources
                .iter()
                .filter_map(|(_, on)| on.listed())
                .flatten()
                .collect();
            for event in taken {
                let emitted = sources.iter().any(|(origin, on)| {
                    on.holds(event) && emits(origin).is_none_or(|emits| emits.holds(event))
                });
                if !emitted {
                    problems.push(DefinitionProblem::NoEmitter {
                        consumer: consumer.clone(),
                        sources: sources
                            .iter()
                            .map(|(origin, _)| origin.name().clone())
                            .collect(),
                        event: event.clone(),
                    });
                }
            }
        }
        problems
    }

    /// Each read a query waits for that the model does not hold (upstream's
    /// `UnknownWait`): no block of its kind and name, or, for one a type
    /// declared, one of another type.
    pub(super) fn unknown_waits(&self) -> Vec<DefinitionProblem> {
        let held = |wait: &Wait, ty: Option<TypeId>| {
            // The type of the block of its kind and name, if the model has one.
            let found = match wait {
                Wait::Projection(name) => self
                    .projections
                    .iter()
                    .find(|p| p.name == *name)
                    .map(|p| p.ty),
                Wait::View(name) => self.view(name).map(|view| view.ty),
                Wait::Stream(name) => self.streams.iter().find(|s| s.name == *name).map(|s| s.ty),
            };
            found.is_some_and(|found| ty.is_none() || found == ty)
        };
        self.queries
            .iter()
            .flat_map(|query| {
                query
                    .waits
                    .iter()
                    .filter(|(wait, ty)| !held(wait, *ty))
                    .map(|(wait, _)| DefinitionProblem::UnknownWait {
                        query: query.name.clone(),
                        read: wait.name().clone(),
                    })
            })
            .collect()
    }

    /// Each aggregate a decision, rewrite, compaction or relation names
    /// that is not the model's, as a problem of the model.
    pub(super) fn unhosted(&self) -> Vec<DefinitionProblem> {
        let decisions = self.decisions.iter().flat_map(|decision| {
            decision.aggregates.iter().filter_map(|(aggregate, ty)| {
                self.aggregate_of(aggregate, &Key::of_spec(aggregate, *ty))
                    .err()
                    .map(|why| DefinitionProblem::Unhosted {
                        by: OnAggregate::Decision(decision.name.clone()),
                        why,
                    })
            })
        });
        let rewrites = (self.rewrites.iter()).map(|spec| {
            (
                &spec.listing,
                OnAggregate::Rewrite(spec.listing.name.clone()),
            )
        });
        let compactions = (self.compactions.iter()).map(|spec| {
            (
                &spec.listing,
                OnAggregate::Compaction(spec.listing.name.clone()),
            )
        });
        let listed = rewrites.chain(compactions).filter_map(|(listing, by)| {
            let why = (self.aggregate_of(&listing.aggregate, &listing.aggregate_key())).err()?;
            Some(DefinitionProblem::Unhosted { by, why })
        });
        let relations = self.rules.iter().flat_map(|rule| {
            rule.over.iter().filter_map(|(aggregate, ty)| {
                self.aggregate_of(aggregate, &Key::of_spec(aggregate, *ty))
                    .err()
                    .map(|why| DefinitionProblem::Unhosted {
                        by: OnAggregate::Relation(rule.id.rule().clone()),
                        why,
                    })
            })
        });
        decisions.chain(listed).chain(relations).collect()
    }

    /// Each of `consumer`'s sources (by origin and type) that is not one of
    /// the model's, as the problem it is.
    pub(super) fn missing_sources<'a>(
        &'a self,
        consumer: &'a Consumer,
        sources: impl Iterator<Item = (&'a Origin, Option<TypeId>)> + 'a,
    ) -> impl Iterator<Item = DefinitionProblem> + 'a {
        sources.filter_map(|(origin, ty)| {
            Some(DefinitionProblem::MissingSource {
                consumer: consumer.clone(),
                missing: self.missing(origin, ty)?,
            })
        })
    }

    /// Why a source is not one of the model's, if it is not: none of that
    /// name, or one of another type than the type it was lowered from.
    fn missing(&self, origin: &Origin, ty: Option<TypeId>) -> Option<MissingSource> {
        match origin {
            Origin::Aggregate(name) => match self.aggregate(name) {
                None => Some(MissingSource::NoAggregate(name.clone())),
                Some(def) if ty.is_some() && def.ty != ty => {
                    Some(MissingSource::OtherAggregate(name.clone()))
                }
                Some(_) => None,
            },
            Origin::View(name) => match self.view(name) {
                None => Some(MissingSource::NoView(name.clone())),
                Some(def) if ty.is_some() && def.ty != ty => {
                    Some(MissingSource::OtherView(name.clone()))
                }
                Some(_) => None,
            },
        }
    }

    /// Views that fold each other's emitted events round in a circle, if any do.
    pub(super) fn view_cycle(&self) -> Option<Vec<Name>> {
        fn visit(
            def: &ModelDef,
            name: &Name,
            path: &mut Vec<Name>,
            done: &mut Vec<Name>,
        ) -> Option<Vec<Name>> {
            if let Some(at) = path.iter().position(|other| other == name) {
                let mut cycle = path[at..].to_vec();
                cycle.push(name.clone());
                return Some(cycle);
            }
            if done.contains(name) {
                return None;
            }
            path.push(name.clone());
            // The views that fold this one's events.
            for view in &def.views {
                if view
                    .sources
                    .iter()
                    .any(|source| matches!(&source.origin, Origin::View(of) if of == name))
                    && let Some(cycle) = visit(def, &view.name, path, done)
                {
                    return Some(cycle);
                }
            }
            path.pop();
            done.push(name.clone());
            None
        }
        let mut done = Vec::new();
        self.views
            .iter()
            .find_map(|view| visit(self, &view.name, &mut Vec::new(), &mut done))
    }
}
