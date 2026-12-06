//! Building a model of specs: each block hosted in the order it was declared,
//! then the whole checked.

use crate::definition::{BlockKind, Consumer, DefinitionError, DefinitionProblem};
use crate::dynamic::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, Name, OperationSpec, PolicySpec,
    ProjectionSpec, QuerySpec, RewriteSpec, SagaSpec, StreamSpec, ViewSpec,
};
use crate::model::{DecidedBy, Decider, Decides, Model, ModelDef, ModelRule};
use std::rc::Rc;

use super::{Block, ModelSpec};

impl ModelSpec {
    /// Host every block in the order it was declared, then check the whole:
    /// every problem in the declaration, or the model.
    ///
    /// # Errors
    /// Every problem found in the declaration.
    pub fn build(self) -> Result<Model, DefinitionError> {
        let mut hosting = Hosting {
            def: ModelDef::new(self.name),
            problems: Vec::new(),
        };
        for block in self.blocks {
            match block {
                Block::Aggregate(spec) => hosting.host_aggregate(spec),
                Block::View(spec) => hosting.host_view(spec),
                Block::Policy(spec) => hosting.host_policy(spec),
                Block::Projection(spec) => hosting.host_projection(spec),
                Block::Stream(spec) => hosting.host_stream(spec),
                Block::Decision(spec) => hosting.host_decision(spec),
                Block::Rewrite(spec) => hosting.host_rewrite(spec),
                Block::Compaction(spec) => hosting.host_compaction(spec),
                Block::Query(spec) => hosting.host_query(spec),
                Block::Saga(spec) => hosting.host_saga(spec),
                Block::Operation(spec) => hosting.host_operation(spec),
                Block::Rule(rule) => hosting.host_rule(rule),
                Block::Refused(problem) => hosting.problems.push(problem),
            }
        }
        hosting.finish()
    }
}

/// A model being hosted block by block, and the problems found so far.
struct Hosting {
    def: ModelDef,
    problems: Vec<DefinitionProblem>,
}

impl Hosting {
    /// Host an aggregate: its name is its streams', its rules are named
    /// apart, and each command it decides has no other decider.
    fn host_aggregate(&mut self, spec: AggregateSpec) {
        let name = spec.name.clone();
        if name.is_empty() || name.contains('/') {
            self.problems.push(DefinitionProblem::BadName {
                kind: BlockKind::Aggregate,
                name: name.clone(),
            });
        }
        if self.def.aggregate(&name).is_some() {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Aggregate,
                name,
            });
            return;
        }
        for (i, rule) in spec.invariants.iter().enumerate() {
            if spec.invariants[..i]
                .iter()
                .any(|other| other.name == rule.name)
            {
                self.problems.push(DefinitionProblem::TwoInvariants {
                    aggregate: name.clone(),
                    rule: rule.name.clone(),
                });
            }
        }
        for (i, rule) in spec.transitions.iter().enumerate() {
            if spec.transitions[..i]
                .iter()
                .any(|other| other.name == rule.name)
                || spec.invariants.iter().any(|other| other.name == rule.name)
            {
                self.problems.push(DefinitionProblem::TwoRules {
                    aggregate: name.clone(),
                    rule: rule.name.clone(),
                });
            }
        }
        let aggregate = self.def.aggregates.len();
        let commands: Vec<(Key, Name)> = spec
            .commands
            .iter()
            .map(|command| {
                (
                    Key::of_spec(&command.name, command.ty),
                    command.name.clone(),
                )
            })
            .collect();
        self.def.aggregates.push(spec);
        for (command, (key, command_name)) in commands.into_iter().enumerate() {
            self.decides(
                key,
                &command_name,
                Decider::Aggregate(name.clone()),
                DecidedBy::Aggregate { aggregate, command },
            );
        }
    }

    /// One decider per command.
    fn decides(&mut self, key: Key, name: &Name, decider: Decider, by: DecidedBy) {
        if let Some(first) = self.def.commands.get(&key) {
            self.problems.push(DefinitionProblem::TwoDeciders {
                command: name.clone(),
                first: first.decider.clone(),
                second: decider,
            });
            return;
        }
        self.def.commands.insert(key, Decides { decider, by });
    }

    /// Host a view: its name is its own and its streams', and it folds each
    /// source once.
    fn host_view(&mut self, spec: ViewSpec) {
        let name = &spec.name;
        if self.def.views.iter().any(|v| v.name == *name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::View,
                name: name.clone(),
            });
            return;
        }
        if name.is_empty() || name.contains('/') {
            self.problems.push(DefinitionProblem::BadName {
                kind: BlockKind::View,
                name: name.clone(),
            });
        }
        for (i, source) in spec.sources.iter().enumerate() {
            if spec.sources[..i]
                .iter()
                .any(|other| other.origin == source.origin)
            {
                self.problems.push(DefinitionProblem::SourceTwice {
                    consumer: Consumer::View(name.clone()),
                    origin: source.origin.clone(),
                });
            }
        }
        self.def.views.push(spec);
    }

    /// Host a policy: its name is its own, and it reacts to each source once,
    /// and to one at least.
    fn host_policy(&mut self, spec: PolicySpec) {
        let name = &spec.name;
        if self.def.policies.iter().any(|p| p.name == *name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Policy,
                name: name.clone(),
            });
            return;
        }
        for (i, source) in spec.sources.iter().enumerate() {
            if spec.sources[..i]
                .iter()
                .any(|other| other.origin == source.origin)
            {
                self.problems.push(DefinitionProblem::SourceTwice {
                    consumer: Consumer::Policy(name.clone()),
                    origin: source.origin.clone(),
                });
            }
        }
        if spec.sources.is_empty() {
            self.problems.push(DefinitionProblem::NoSources {
                consumer: Consumer::Policy(name.clone()),
            });
        }
        self.def.policies.push(spec);
    }

    /// Host a projection: its name is its own, and it consumes each source
    /// once, and one at least.
    fn host_projection(&mut self, spec: ProjectionSpec) {
        let name = &spec.name;
        if self.def.projections.iter().any(|p| p.name == *name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Projection,
                name: name.clone(),
            });
            return;
        }
        for (i, source) in spec.sources.iter().enumerate() {
            if spec.sources[..i]
                .iter()
                .any(|other| other.origin == source.origin)
            {
                self.problems.push(DefinitionProblem::SourceTwice {
                    consumer: Consumer::Projection(name.clone()),
                    origin: source.origin.clone(),
                });
            }
        }
        if spec.sources.is_empty() {
            self.problems.push(DefinitionProblem::NoSources {
                consumer: Consumer::Projection(name.clone()),
            });
        }
        self.def.projections.push(spec);
    }

    /// Host a stream: its name is its own.
    fn host_stream(&mut self, spec: StreamSpec) {
        if self.def.streams.iter().any(|known| known.name == spec.name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Stream,
                name: spec.name,
            });
            return;
        }
        self.def.streams.push(spec);
    }

    /// Host a query: its name is its own.
    fn host_query(&mut self, spec: QuerySpec) {
        if self.def.queries.iter().any(|q| q.name == spec.name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Query,
                name: spec.name,
            });
            return;
        }
        self.def.queries.push(spec);
    }

    /// Host a rule of the model's: its name is its own.
    fn host_rule(&mut self, rule: ModelRule) {
        if self.def.rules.iter().any(|other| other.name == rule.name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::ModelRule,
                name: rule.name.clone(),
            });
        }
        self.def.rules.push(rule);
    }

    /// Host a decision: its command has no other decider.
    fn host_decision(&mut self, spec: DecisionSpec) {
        if self
            .def
            .decisions
            .iter()
            .any(|other| other.name == spec.name)
        {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Decision,
                name: spec.name,
            });
            return;
        }
        let key = Key::of_spec(&spec.command, spec.command_ty);
        let (command, decider) = (spec.command.clone(), Decider::Decision(spec.name.clone()));
        self.def.decisions.push(spec);
        let by = DecidedBy::Decision(self.def.decisions.len() - 1);
        self.decides(key, &command, decider, by);
    }

    /// List a rewrite: its name is its own.
    fn host_rewrite(&mut self, spec: RewriteSpec) {
        if self
            .def
            .rewrites
            .iter()
            .any(|other| other.name == spec.name)
        {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Rewrite,
                name: spec.name,
            });
            return;
        }
        self.def.rewrites.push(spec);
    }

    /// List a compaction: its name is its own.
    fn host_compaction(&mut self, spec: CompactionSpec) {
        if self
            .def
            .compactions
            .iter()
            .any(|other| other.name == spec.name)
        {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Compaction,
                name: spec.name,
            });
            return;
        }
        self.def.compactions.push(spec);
    }

    /// Host a saga: its name is its own.
    fn host_saga(&mut self, spec: SagaSpec) {
        if self.def.sagas.iter().any(|s| s.name == spec.name) {
            self.problems.push(DefinitionProblem::Duplicate {
                kind: BlockKind::Saga,
                name: spec.name,
            });
            return;
        }
        self.def.sagas.push(spec);
    }

    /// Host an external operation: its system and name are its own.
    fn host_operation(&mut self, spec: OperationSpec) {
        if self.def.operations.contains(&spec) {
            self.problems.push(DefinitionProblem::DuplicateOperation {
                system: spec.system,
                name: spec.name,
            });
            return;
        }
        self.def.operations.push(spec);
    }

    /// Check the whole declaration: every problem in it, or the model.
    fn finish(mut self) -> Result<Model, DefinitionError> {
        if self.def.name.is_empty() {
            self.problems.push(DefinitionProblem::Unnamed);
        }
        for view in &self.def.views {
            for source in &view.sources {
                if let Some(missing) = self.def.missing(&source.origin, source.ty) {
                    self.problems.push(DefinitionProblem::MissingSource {
                        consumer: Consumer::View(view.name.clone()),
                        missing,
                    });
                }
            }
        }
        for policy in &self.def.policies {
            for source in &policy.sources {
                if let Some(missing) = self.def.missing(&source.origin, source.ty) {
                    self.problems.push(DefinitionProblem::MissingSource {
                        consumer: Consumer::Policy(policy.name.clone()),
                        missing,
                    });
                }
            }
        }
        let mut writers: Vec<(&Name, &Name)> = Vec::new();
        for projection in &self.def.projections {
            for source in &projection.sources {
                if let Some(missing) = self.def.missing(&source.origin, source.ty) {
                    self.problems.push(DefinitionProblem::MissingSource {
                        consumer: Consumer::Projection(projection.name.clone()),
                        missing,
                    });
                }
            }
            for written in &projection.writes {
                let stream = &written.name;
                if self.def.streams.iter().any(|known| known.name == *stream)
                    && !self.def.streams.contains(written)
                {
                    self.problems.push(DefinitionProblem::ForeignStream {
                        projection: projection.name.clone(),
                        stream: stream.clone(),
                    });
                } else if !self.def.streams.contains(written) {
                    self.problems.push(DefinitionProblem::UnknownStream {
                        projection: projection.name.clone(),
                        stream: stream.clone(),
                    });
                } else if let Some((_, first)) = writers.iter().find(|(s, _)| *s == stream) {
                    // Upstream's TwoWriters (DefinitionError.ts).
                    self.problems.push(DefinitionProblem::TwoWriters {
                        stream: stream.clone(),
                        first: (*first).clone(),
                        second: projection.name.clone(),
                    });
                } else {
                    writers.push((stream, &projection.name));
                }
            }
        }
        let unhosted = self.def.unhosted();
        self.problems.extend(unhosted);
        let shared = self.def.shared_names();
        self.problems.extend(shared);
        let unknown = self.def.unknown_waits();
        self.problems.extend(unknown);
        let unemitted = self.def.no_emitters();
        self.problems.extend(unemitted);
        if let Some(cycle) = self.def.view_cycle() {
            self.problems.push(DefinitionProblem::ViewCycle(cycle));
        }
        if self.problems.is_empty() {
            Ok(Model(Rc::new(self.def)))
        } else {
            Err(DefinitionError {
                model: self.def.name,
                problems: self.problems,
            })
        }
    }
}
