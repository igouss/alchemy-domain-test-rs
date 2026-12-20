//! The checks of the whole model, once every block is hosted.

use super::hosting::Hosting;
use super::reach::emits;
use crate::block::{Name, Origin};
use crate::definition::{BlockRef, Consumer, DefinitionProblem, MissingSource, OnAggregate};
use crate::dynamic::{ViewDef, Wait, WaitKind};
use std::any::TypeId;
use std::collections::BTreeSet;

impl Hosting {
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
        for view in self.views.iter().filter(|view| self.aggregate(&view.name).is_some()) {
            shared(&view.name);
        }
        for stream in self.streams.iter().filter(|stream| source(&stream.name)) {
            shared(&stream.name);
        }
        let command = |name: &Name| {
            self.aggregates
                .iter()
                .any(|aggregate| aggregate.commands.iter().any(|command| command.name == *name))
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
    /// sources emits (upstream's `NoEmitter`; see [`emits`]).
    pub(super) fn no_emitters(&self) -> Vec<DefinitionProblem> {
        // A source the model lacks is a problem of its own: it emits anything.
        let emits = |origin: &Origin| {
            let held = match origin {
                Origin::Aggregate(name) => self.aggregate(name).is_some(),
                Origin::View(name) => self.view(name).is_some(),
            };
            held.then(|| emits(&self.aggregates, &self.views, origin))
        };
        let policies = self.policies.iter().map(|policy| {
            let sources = policy.sources.iter().map(|source| (&source.origin, &source.on));
            (BlockRef::new(Consumer::Policy, &policy.name), sources.collect::<Vec<_>>())
        });
        let projections = self.projections.iter().map(|projection| {
            let sources = projection.sources.iter().map(|source| (&source.origin, &source.on));
            (BlockRef::new(Consumer::Projection, &projection.name), sources.collect::<Vec<_>>())
        });
        let mut problems = Vec::new();
        for (consumer, sources) in policies.chain(projections) {
            let taken: BTreeSet<&Name> =
                sources.iter().filter_map(|(_, on)| on.listed()).flatten().collect();
            for event in taken {
                let emitted = sources.iter().any(|(origin, on)| {
                    on.holds(event) && emits(origin).is_none_or(|emits| emits.holds(event))
                });
                if !emitted {
                    problems.push(DefinitionProblem::NoEmitter {
                        consumer: consumer.clone(),
                        sources: sources.iter().map(|(origin, _)| origin.name().clone()).collect(),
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
        let held = |wait: &Wait| {
            let name = wait.target.name();
            let found = match wait.kind {
                WaitKind::Projection => {
                    self.projections.iter().find(|p| p.name == *name).map(|p| p.ty)
                }
                WaitKind::View => self.view(name).map(|view| view.ty),
                WaitKind::Stream => self.streams.iter().find(|s| s.name == *name).map(|s| s.ty),
            };
            let ty = wait.target.ty();
            found.is_some_and(|found| ty.is_none() || found == ty)
        };
        self.queries
            .iter()
            .flat_map(|query| {
                query.waits.iter().filter(|wait| !held(wait)).map(|wait| {
                    DefinitionProblem::UnknownWait { query: query.name.clone(), read: wait.block() }
                })
            })
            .collect()
    }

    /// Each aggregate a decision, rewrite, compaction or relation names
    /// that is not the model's, as a problem of the model.
    pub(super) fn unhosted(&self) -> Vec<DefinitionProblem> {
        let decisions = self.decisions.iter().flat_map(|decision| {
            decision.aggregates.iter().filter_map(|aggregate| {
                self.aggregate_of(aggregate).err().map(|why| DefinitionProblem::Unhosted {
                    by: BlockRef::new(OnAggregate::Decision, &decision.command),
                    why,
                })
            })
        });
        let rewrites = (self.rewrites.iter())
            .map(|spec| (&spec.listing, BlockRef::new(OnAggregate::Rewrite, spec.name())));
        let compactions = (self.compactions.iter())
            .map(|spec| (&spec.listing, BlockRef::new(OnAggregate::Compaction, spec.name())));
        let listed = rewrites.chain(compactions).filter_map(|(listing, by)| {
            let why = self.aggregate_of(&listing.aggregate).err()?;
            Some(DefinitionProblem::Unhosted { by, why })
        });
        let relations = self.rules.iter().flat_map(|rule| {
            rule.over().iter().filter_map(|aggregate| {
                self.aggregate_of(aggregate).err().map(|why| DefinitionProblem::Unhosted {
                    by: BlockRef::new(OnAggregate::Relation, rule.id.rule()),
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
        consumer: &'a BlockRef<Consumer>,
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
        #[derive(Clone, Copy)]
        enum Mark {
            Visiting,
            Done,
        }
        fn visit(
            views: &[ViewDef],
            v: usize,
            marks: &mut [Option<Mark>],
            path: &mut Vec<usize>,
        ) -> Option<Vec<Name>> {
            match marks[v] {
                Some(Mark::Visiting) => {
                    let at = path.iter().position(|&other| other == v).unwrap_or(0);
                    let mut cycle: Vec<Name> =
                        path[at..].iter().map(|&i| views[i].name.clone()).collect();
                    cycle.push(views[v].name.clone());
                    return Some(cycle);
                }
                Some(Mark::Done) => return None,
                None => {}
            }
            marks[v] = Some(Mark::Visiting);
            path.push(v);
            let name = &views[v].name;
            // The views that fold this one's events.
            for (next, view) in views.iter().enumerate() {
                if view
                    .sources
                    .iter()
                    .any(|source| matches!(&source.origin, Origin::View(of) if of == name))
                    && let Some(cycle) = visit(views, next, marks, path)
                {
                    return Some(cycle);
                }
            }
            path.pop();
            marks[v] = Some(Mark::Done);
            None
        }
        let mut marks = vec![None; self.views.len()];
        let mut path = Vec::new();
        (0..self.views.len()).find_map(|v| visit(&self.views, v, &mut marks, &mut path))
    }
}
