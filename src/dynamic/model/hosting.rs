//! Building a model of specs: each block hosted in the order it was declared,
//! then the whole checked.

use crate::Model;
use crate::block::{Name, Origin};
use crate::definition::{
    BlockKind, BlockRef, Consumer, DefinitionError, DefinitionProblem, NotInModel,
};
use crate::dynamic::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, OperationRef, PolicySpec, ProjectionSpec,
    QuerySpec, RewriteSpec, SagaSpec, StreamDef, StreamSpec, ViewDef, ViewSpec,
};
use crate::model::{DecidedBy, Decider, Decides, ModelDef, ModelParts, ModelRule};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

use super::{Block, ModelSpec};

impl ModelSpec {
    /// Host every block in the order it was declared, then each operation, then check the
    /// whole: every problem in the declaration, or the model.
    pub(crate) fn build(self) -> Result<Model, DefinitionError> {
        let mut hosting = Hosting::new(self.name);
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

/// A model being hosted block by block, before its consumers are indexed.
pub(super) struct Hosting {
    pub(super) name: Name,
    pub(super) aggregates: Vec<AggregateSpec>,
    pub(super) views: Vec<ViewDef>,
    pub(super) policies: Vec<PolicySpec>,
    pub(super) projections: Vec<ProjectionSpec>,
    pub(super) streams: Vec<StreamDef>,
    pub(super) queries: Vec<QuerySpec>,
    pub(super) decisions: Vec<DecisionSpec>,
    pub(super) commands: HashMap<Key, Decides>,
    pub(super) sagas: Vec<SagaSpec>,
    pub(super) rewrites: Vec<RewriteSpec>,
    pub(super) compactions: Vec<CompactionSpec>,
    pub(super) operations: Vec<OperationRef>,
    pub(super) rules: Vec<ModelRule>,
    problems: Vec<DefinitionProblem>,
}

impl Hosting {
    fn new(name: Name) -> Hosting {
        Hosting {
            name,
            aggregates: Vec::new(),
            views: Vec::new(),
            policies: Vec::new(),
            projections: Vec::new(),
            streams: Vec::new(),
            queries: Vec::new(),
            decisions: Vec::new(),
            commands: HashMap::new(),
            sagas: Vec::new(),
            rewrites: Vec::new(),
            compactions: Vec::new(),
            operations: Vec::new(),
            rules: Vec::new(),
            problems: Vec::new(),
        }
    }

    pub(super) fn aggregate(&self, name: &str) -> Option<&AggregateSpec> {
        self.aggregates.iter().find(|a| a.name == name)
    }

    pub(super) fn view(&self, name: &str) -> Option<&ViewDef> {
        self.views.iter().find(|v| v.name == name)
    }

    pub(super) fn aggregate_of(&self, key: &Key) -> Result<usize, NotInModel> {
        let name = key.name();
        let at = (self.aggregates.iter()).position(|a| a.name == *name).ok_or_else(|| {
            NotInModel::Absent {
                model: self.name.clone(),
                block: BlockRef::new(BlockKind::Aggregate, name),
            }
        })?;
        if self.aggregates[at].ty == key.ty() {
            Ok(at)
        } else {
            Err(NotInModel::OtherType {
                model: self.name.clone(),
                block: BlockRef::new(BlockKind::Aggregate, name),
            })
        }
    }

    /// Host an aggregate: its name is its streams', its rules are named
    /// apart, and each command it decides has no other decider.
    fn host_aggregate(&mut self, spec: AggregateSpec) {
        let name = spec.name.clone();
        if name.is_empty() || name.contains('/') {
            self.problems
                .push(DefinitionProblem::BadName(BlockRef::new(BlockKind::Aggregate, &name)));
        }
        if self.taken(BlockKind::Aggregate, &name, self.aggregate(&name).is_some()) {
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
        let aggregate = self.aggregates.len();
        let commands: Vec<Key> =
            (spec.commands.iter()).map(|command| Key::of_spec(&command.name, command.ty)).collect();
        self.aggregates.push(spec);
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
        match self.commands.entry(key) {
            Entry::Vacant(slot) => {
                slot.insert(Decides { decider, by });
                true
            }
            Entry::Occupied(slot) => {
                let command = slot.key().name().clone();
                let first = slot.get().decider.clone();
                self.problems.push(match (first.kind, decider.kind) {
                    (Decider::Aggregate, Decider::Aggregate) if first == decider => {
                        DefinitionProblem::ListedTwice { aggregate: decider.name, command }
                    }
                    (Decider::Decision, Decider::Aggregate) => {
                        DefinitionProblem::ImplementedTwice {
                            command,
                            first: decider,
                            second: first,
                        }
                    }
                    _ => DefinitionProblem::ImplementedTwice { command, first, second: decider },
                });
                false
            }
        }
    }

    /// Host a view: its name is its own and its streams', it folds each
    /// source once, and one that guards its reads has its validator.
    fn host_view(&mut self, spec: ViewSpec) {
        let name = &spec.name;
        if self.taken(BlockKind::View, name, self.views.iter().any(|v| v.name == *name)) {
            return;
        }
        if name.is_empty() || name.contains('/') {
            self.problems.push(DefinitionProblem::BadName(BlockRef::new(BlockKind::View, name)));
        }
        let origins = spec.sources.iter().map(|source| &source.origin);
        self.sources(&BlockRef::new(Consumer::View, name), origins);
        let guard = spec.guard.into_validated().unwrap_or_else(|()| {
            self.problems.push(DefinitionProblem::UnvalidatedRead {
                entity: BlockRef::new(BlockKind::View, name),
            });
            None
        });
        self.views.push(ViewDef {
            name: spec.name,
            ty: spec.ty,
            initial: spec.initial,
            declares: spec.declares,
            sources: spec.sources,
            guard,
        });
    }

    /// Host a policy: its name is its own, and it reacts to each source once,
    /// and to one at least.
    fn host_policy(&mut self, spec: PolicySpec) {
        let name = &spec.name;
        if self.taken(BlockKind::Policy, name, self.policies.iter().any(|p| p.name == *name)) {
            return;
        }
        let consumer = BlockRef::new(Consumer::Policy, name);
        self.sources(&consumer, spec.sources.iter().map(|source| &source.origin));
        if spec.sources.is_empty() {
            self.problems.push(DefinitionProblem::NoSources { consumer });
        }
        self.policies.push(spec);
    }

    /// Host a projection: its name is its own, and it consumes each source
    /// once, and one at least.
    fn host_projection(&mut self, spec: ProjectionSpec) {
        let name = &spec.name;
        if self.taken(BlockKind::Projection, name, self.projections.iter().any(|p| p.name == *name))
        {
            return;
        }
        let consumer = BlockRef::new(Consumer::Projection, name);
        self.sources(&consumer, spec.sources.iter().map(|source| &source.origin));
        if spec.sources.is_empty() {
            self.problems.push(DefinitionProblem::NoSources { consumer });
        }
        self.projections.push(spec);
    }

    /// Host a stream: its name is its own, and one that guards its reads
    /// has its validator.
    fn host_stream(&mut self, spec: StreamSpec) {
        if self.taken(
            BlockKind::Stream,
            &spec.name,
            self.streams.iter().any(|known| known.name == spec.name),
        ) {
            return;
        }
        let guard = spec.guard.into_validated().unwrap_or_else(|()| {
            self.problems.push(DefinitionProblem::UnvalidatedRead {
                entity: BlockRef::new(BlockKind::Stream, &spec.name),
            });
            None
        });
        self.streams.push(StreamDef { name: spec.name, ty: spec.ty, guard });
    }

    /// Host a query: its name is its own.
    fn host_query(&mut self, spec: QuerySpec) {
        if self.taken(
            BlockKind::Query,
            &spec.name,
            self.queries.iter().any(|q| q.name == spec.name),
        ) {
            return;
        }
        self.queries.push(spec);
    }

    /// Host a rule of the model's: its name is its own.
    fn host_rule(&mut self, rule: ModelRule) {
        let name = rule.id.rule();
        let taken = self.rules.iter().any(|other| other.id.rule() == name);
        self.taken(BlockKind::ModelRule, name, taken);
        self.rules.push(rule);
    }

    /// Host a decision: its command has no other decider.
    fn host_decision(&mut self, spec: DecisionSpec) {
        let key = Key::of_spec(&spec.command, spec.command_ty);
        let by = DecidedBy::Decision(self.decisions.len());
        if self.decides(key, BlockRef::new(Decider::Decision, &spec.command), by) {
            self.decisions.push(spec);
        }
    }

    /// List a rewrite: its name is its own.
    fn host_rewrite(&mut self, spec: RewriteSpec) {
        let name = spec.name();
        let taken = self.rewrites.iter().any(|other| other.name() == name);
        if self.taken(BlockKind::Rewrite, name, taken) {
            return;
        }
        self.rewrites.push(spec);
    }

    /// List a compaction: its name is its own.
    fn host_compaction(&mut self, spec: CompactionSpec) {
        let name = spec.name();
        let taken = self.compactions.iter().any(|other| other.name() == name);
        if self.taken(BlockKind::Compaction, name, taken) {
            return;
        }
        self.compactions.push(spec);
    }

    /// Host a saga: its name is its own.
    fn host_saga(&mut self, spec: SagaSpec) {
        if self.taken(BlockKind::Saga, &spec.name, self.sagas.iter().any(|s| s.name == spec.name)) {
            return;
        }
        self.sagas.push(spec);
    }

    /// Host an external operation: its system and name are its own.
    fn host_operation(&mut self, operation: OperationRef) {
        self.operations.push(operation);
    }

    /// Check the whole declaration: every problem in it, or the model.
    fn finish(mut self) -> Result<Model, DefinitionError> {
        if self.name.is_empty() {
            self.problems.push(DefinitionProblem::Unnamed);
        }
        let mut problems = std::mem::take(&mut self.problems);
        for view in &self.views {
            let sources = view.sources.iter().map(|source| (&source.origin, source.ty));
            let consumer = BlockRef::new(Consumer::View, &view.name);
            problems.extend(self.missing_sources(&consumer, sources));
        }
        for policy in &self.policies {
            let sources = policy.sources.iter().map(|source| (&source.origin, source.ty));
            let consumer = BlockRef::new(Consumer::Policy, &policy.name);
            problems.extend(self.missing_sources(&consumer, sources));
        }
        let mut writers: Vec<(&Name, &Name)> = Vec::new();
        for projection in &self.projections {
            let sources = (projection.sources.iter()).map(|source| (&source.origin, source.ty));
            let consumer = BlockRef::new(Consumer::Projection, &projection.name);
            problems.extend(self.missing_sources(&consumer, sources));
            for written in &projection.writes {
                let stream = &written.name;
                match self.streams.iter().find(|known| known.name == *stream) {
                    None => problems.push(DefinitionProblem::UnknownStream {
                        projection: projection.name.clone(),
                        stream: stream.clone(),
                    }),
                    Some(known) if known.ty != written.ty => {
                        problems.push(DefinitionProblem::ForeignStream {
                            projection: projection.name.clone(),
                            stream: stream.clone(),
                        });
                    }
                    Some(_) => {
                        if let Some((_, first)) = writers.iter().find(|(s, _)| *s == stream) {
                            // Upstream's TwoWriters (DefinitionError.ts).
                            problems.push(DefinitionProblem::TwoWriters {
                                stream: stream.clone(),
                                first: (*first).clone(),
                                second: projection.name.clone(),
                            });
                        } else {
                            writers.push((stream, &projection.name));
                        }
                    }
                }
            }
        }
        problems.extend(self.unhosted());
        problems.extend(self.shared_names());
        problems.extend(self.unknown_waits());
        problems.extend(self.no_emitters());
        if let Some(cycle) = self.view_cycle() {
            problems.push(DefinitionProblem::ViewCycle(cycle));
        }
        let mut def = ModelDef::new(ModelParts {
            name: self.name,
            aggregates: self.aggregates,
            views: self.views,
            policies: self.policies,
            projections: self.projections,
            streams: self.streams,
            queries: self.queries,
            decisions: self.decisions,
            commands: self.commands,
            sagas: self.sagas,
            rewrites: self.rewrites,
            compactions: self.compactions,
            operations: self.operations,
            rules: self.rules,
        });
        let mut kept_ops: Vec<OperationRef> = Vec::with_capacity(def.operations.len());
        for operation in std::mem::take(&mut def.operations) {
            if kept_ops.iter().any(|declared| declared.key == operation.key) {
                problems.push(DefinitionProblem::DuplicateOperation {
                    system: operation.key.system().clone(),
                    name: operation.key.name().clone(),
                });
            } else {
                kept_ops.push(operation);
            }
        }
        def.operations = kept_ops;
        if problems.is_empty() {
            Ok(Model(Rc::new(def)))
        } else {
            Err(DefinitionError { model: def.name, problems })
        }
    }
}
