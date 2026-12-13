//! Building a model of specs: each block hosted in the order it was declared,
//! then the whole checked.

use crate::Model;
use crate::block::{Name, Origin};
use crate::definition::{BlockKind, BlockRef, Consumer, DefinitionError, DefinitionProblem};
use crate::dynamic::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, OperationKey, OperationRef, PolicySpec,
    ProjectionSpec, QuerySpec, RewriteSpec, SagaSpec, StreamSpec, ViewSpec,
};
use crate::model::{DecidedBy, Decider, Decides, ModelDef, ModelRule};
use std::rc::Rc;

use super::{Block, ModelSpec};

impl ModelSpec {
    /// Host every block in the order it was declared, then each operation, then check the
    /// whole: every problem in the declaration, or the model.
    ///
    /// # Errors
    /// Every problem found in the declaration.
    pub(crate) fn build(self) -> Result<Model, DefinitionError> {
        let mut hosting = Hosting { def: ModelDef::new(self.name), problems: Vec::new() };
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
                Block::Rule(rule) => hosting.host_rule(rule),
                Block::Refused(problem) => hosting.problems.push(problem),
            }
        }
        for operation in self.operations {
            hosting.host_operation(operation);
        }
        hosting.finish()
    }
}

/// A model being hosted block by block.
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
            self.problems
                .push(DefinitionProblem::BadName(BlockRef::new(BlockKind::Aggregate, &name)));
        }
        if self.taken(BlockKind::Aggregate, &name, self.def.aggregate(&name).is_some()) {
            return;
        }
        for (i, rule) in spec.invariants.iter().enumerate() {
            if spec.invariants[..i].iter().any(|other| other.name == rule.name) {
                self.problems.push(DefinitionProblem::TwoInvariants {
                    aggregate: name.clone(),
                    rule: rule.name.clone(),
                });
            }
        }
        for (i, rule) in spec.transitions.iter().enumerate() {
            let named = rule.id.rule();
            if spec.transitions[..i].iter().any(|other| other.id == rule.id)
                || spec.invariants.iter().any(|other| other.name == *named)
            {
                self.problems.push(DefinitionProblem::TwoRules {
                    aggregate: name.clone(),
                    rule: named.clone(),
                });
            }
        }
        let aggregate = self.def.aggregates.len();
        let commands: Vec<Key> =
            (spec.commands.iter()).map(|command| Key::of_spec(&command.name, command.ty)).collect();
        self.def.aggregates.push(spec);
        for (command, key) in commands.into_iter().enumerate() {
            let by = DecidedBy::Aggregate { aggregate, command };
            self.decides(key, BlockRef::new(Decider::Aggregate, &name), by);
        }
    }

    /// Whether a block's name is `taken` by another of its kind: a problem.
    fn taken(&mut self, kind: BlockKind, name: &Name, taken: bool) -> bool {
        if taken {
            self.problems.push(DefinitionProblem::Duplicate(BlockRef::new(kind, name)));
        }
        taken
    }

    /// A consumer consumes each source once.
    fn sources<'a>(
        &mut self,
        consumer: &BlockRef<Consumer>,
        origins: impl Iterator<Item = &'a Origin>,
    ) {
        let mut seen: Vec<&Origin> = Vec::new();
        for origin in origins {
            if seen.contains(&origin) {
                self.problems.push(DefinitionProblem::SourceTwice {
                    consumer: consumer.clone(),
                    origin: origin.clone(),
                });
            }
            seen.push(origin);
        }
    }

    /// One decider per command: whether `decider` is its first. Two name
    /// an aggregate before a decision, as upstream hosts every aggregate first.
    fn decides(&mut self, key: Key, decider: BlockRef<Decider>, by: DecidedBy) -> bool {
        let Some(first) = self.def.commands.get(&key) else {
            self.def.commands.insert(key, Decides { decider, by });
            return true;
        };
        let command = key.name.clone();
        let first = first.decider.clone();
        self.problems.push(match (first.kind, decider.kind) {
            (Decider::Aggregate, Decider::Aggregate) if first == decider => {
                DefinitionProblem::ListedTwice { aggregate: decider.name, command }
            }
            (Decider::Decision, Decider::Aggregate) => {
                DefinitionProblem::ImplementedTwice { command, first: decider, second: first }
            }
            _ => DefinitionProblem::ImplementedTwice { command, first, second: decider },
        });
        false
    }

    /// Host a view: its name is its own and its streams', it folds each
    /// source once, and one that guards its reads has its validator.
    fn host_view(&mut self, spec: ViewSpec) {
        let name = &spec.name;
        if self.taken(BlockKind::View, name, self.def.views.iter().any(|v| v.name == *name)) {
            return;
        }
        if name.is_empty() || name.contains('/') {
            self.problems.push(DefinitionProblem::BadName(BlockRef::new(BlockKind::View, name)));
        }
        let origins = spec.sources.iter().map(|source| &source.origin);
        self.sources(&BlockRef::new(Consumer::View, name), origins);
        let unvalidated = spec.guard.guarded() && spec.guard.validator.is_none();
        self.validated(BlockRef::new(BlockKind::View, name), unvalidated);
        self.def.views.push(spec);
    }

    /// A view or a stream that guards its reads has its validator.
    fn validated(&mut self, entity: BlockRef, unvalidated: bool) {
        if unvalidated {
            self.problems.push(DefinitionProblem::UnvalidatedRead { entity });
        }
    }

    /// Host a policy: its name is its own, and it reacts to each source once,
    /// and to one at least.
    fn host_policy(&mut self, spec: PolicySpec) {
        let name = &spec.name;
        if self.taken(BlockKind::Policy, name, self.def.policies.iter().any(|p| p.name == *name)) {
            return;
        }
        let consumer = BlockRef::new(Consumer::Policy, name);
        self.sources(&consumer, spec.sources.iter().map(|source| &source.origin));
        if spec.sources.is_empty() {
            self.problems.push(DefinitionProblem::NoSources { consumer });
        }
        self.def.policies.push(spec);
    }

    /// Host a projection: its name is its own, and it consumes each source
    /// once, and one at least.
    fn host_projection(&mut self, spec: ProjectionSpec) {
        let name = &spec.name;
        if self.taken(
            BlockKind::Projection,
            name,
            self.def.projections.iter().any(|p| p.name == *name),
        ) {
            return;
        }
        let consumer = BlockRef::new(Consumer::Projection, name);
        self.sources(&consumer, spec.sources.iter().map(|source| &source.origin));
        if spec.sources.is_empty() {
            self.problems.push(DefinitionProblem::NoSources { consumer });
        }
        self.def.projections.push(spec);
    }

    /// Host a stream: its name is its own, and one that guards its reads
    /// has its validator.
    fn host_stream(&mut self, spec: StreamSpec) {
        if self.taken(
            BlockKind::Stream,
            &spec.name,
            self.def.streams.iter().any(|known| known.name == spec.name),
        ) {
            return;
        }
        let unvalidated = spec.guard.guarded() && spec.guard.validator.is_none();
        self.validated(BlockRef::new(BlockKind::Stream, &spec.name), unvalidated);
        self.def.streams.push(spec);
    }

    /// Host a query: its name is its own.
    fn host_query(&mut self, spec: QuerySpec) {
        if self.taken(
            BlockKind::Query,
            &spec.name,
            self.def.queries.iter().any(|q| q.name == spec.name),
        ) {
            return;
        }
        self.def.queries.push(spec);
    }

    /// Host a rule of the model's: its name is its own.
    fn host_rule(&mut self, rule: ModelRule) {
        let name = rule.id.rule();
        let taken = self.def.rules.iter().any(|other| other.id.rule() == name);
        self.taken(BlockKind::ModelRule, name, taken);
        self.def.rules.push(rule);
    }

    /// Host a decision: its command has no other decider.
    fn host_decision(&mut self, spec: DecisionSpec) {
        let key = Key::of_spec(&spec.command, spec.command_ty);
        let by = DecidedBy::Decision(self.def.decisions.len());
        if self.decides(key, BlockRef::new(Decider::Decision, &spec.command), by) {
            self.def.decisions.push(spec);
        }
    }

    /// List a rewrite: its name is its own.
    fn host_rewrite(&mut self, spec: RewriteSpec) {
        let name = spec.name();
        let taken = self.def.rewrites.iter().any(|other| other.name() == name);
        if self.taken(BlockKind::Rewrite, name, taken) {
            return;
        }
        self.def.rewrites.push(spec);
    }

    /// List a compaction: its name is its own.
    fn host_compaction(&mut self, spec: CompactionSpec) {
        let name = spec.name();
        let taken = self.def.compactions.iter().any(|other| other.name() == name);
        if self.taken(BlockKind::Compaction, name, taken) {
            return;
        }
        self.def.compactions.push(spec);
    }

    /// Host a saga: its name is its own.
    fn host_saga(&mut self, spec: SagaSpec) {
        if self.taken(
            BlockKind::Saga,
            &spec.name,
            self.def.sagas.iter().any(|s| s.name == spec.name),
        ) {
            return;
        }
        self.def.sagas.push(spec);
    }

    /// Host an external operation: its system and name are its own.
    fn host_operation(&mut self, operation: OperationRef) {
        if self.def.operations.iter().any(|declared| declared.key == operation.key) {
            let OperationKey { system, name, .. } = operation.key;
            self.problems.push(DefinitionProblem::DuplicateOperation { system, name });
            return;
        }
        self.def.operations.push(operation);
    }

    /// Check the whole declaration: every problem in it, or the model.
    fn finish(mut self) -> Result<Model, DefinitionError> {
        if self.def.name.is_empty() {
            self.problems.push(DefinitionProblem::Unnamed);
        }
        for view in &self.def.views {
            let sources = view.sources.iter().map(|source| (&source.origin, source.ty));
            let consumer = BlockRef::new(Consumer::View, &view.name);
            self.problems.extend(self.def.missing_sources(&consumer, sources));
        }
        for policy in &self.def.policies {
            let sources = policy.sources.iter().map(|source| (&source.origin, source.ty));
            let consumer = BlockRef::new(Consumer::Policy, &policy.name);
            self.problems.extend(self.def.missing_sources(&consumer, sources));
        }
        let mut writers: Vec<(&Name, &Name)> = Vec::new();
        for projection in &self.def.projections {
            let sources = (projection.sources.iter()).map(|source| (&source.origin, source.ty));
            let consumer = BlockRef::new(Consumer::Projection, &projection.name);
            self.problems.extend(self.def.missing_sources(&consumer, sources));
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
            self.def.index_consumers();
            Ok(Model(Rc::new(self.def)))
        } else {
            Err(DefinitionError { model: self.def.name, problems: self.problems })
        }
    }
}
