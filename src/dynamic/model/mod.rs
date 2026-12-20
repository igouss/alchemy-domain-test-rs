//! A model defined at run time: its blocks as specs, in the order they are
//! declared. Building it hosts each in turn and checks the whole: every
//! problem a typed model's declaration can have, a spec-built one can too.

mod checks;
mod hosting;
mod reach;

use super::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, OperationRef, PolicySpec, ProjectionSpec,
    QuerySpec, RewriteSpec, SagaSpec, StreamSpec, Val, ViewSpec,
};
use crate::block::Name;
use crate::definition::DefinitionProblem;
use crate::model::{ModelRule, ModelRuleKind, World, Written};
use crate::verify::RuleId;
use std::borrow::Cow;
use std::rc::Rc;

/// One instance a relation of a model defined at run time is given.
#[derive(Clone, Copy, Debug)]
pub struct Related<'a> {
    /// The instance's id, as its stream is keyed.
    pub id: &'a str,
    /// Its state, of the aggregate's state type.
    pub state: &'a Val,
}

/// One block of a model, as it was declared.
enum Block {
    Aggregate(AggregateSpec),
    View(ViewSpec),
    Policy(PolicySpec),
    Projection(ProjectionSpec),
    Stream(StreamSpec),
    Decision(DecisionSpec),
    Rewrite(RewriteSpec),
    Compaction(CompactionSpec),
    Query(QuerySpec),
    Saga(SagaSpec),
    Rule(ModelRule),
    /// A problem the declaration that lowered into the specs found itself:
    /// one no spec can state.
    Refused(DefinitionProblem),
}

/// A model as specs: its blocks in the order they were declared, and the external operations of
/// a model defined at run time, after them. Nothing is checked until [`build`](Self::build), which
/// reports every problem at once.
#[must_use = "a model is declared for nothing until it is built: end it with .build()"]
pub(crate) struct ModelSpec {
    name: Name,
    blocks: Vec<Block>,
    pub(super) operations: Vec<OperationRef>,
}

impl std::fmt::Debug for ModelSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelSpec").field("name", &self.name).finish_non_exhaustive()
    }
}

impl ModelSpec {
    pub(crate) fn new(name: impl Into<Name>) -> ModelSpec {
        ModelSpec { name: name.into(), blocks: Vec::new(), operations: Vec::new() }
    }

    fn declare(mut self, block: Block) -> Self {
        self.blocks.push(block);
        self
    }

    pub(crate) fn aggregate(self, spec: AggregateSpec) -> Self {
        self.declare(Block::Aggregate(spec))
    }

    pub(crate) fn view(self, spec: ViewSpec) -> Self {
        self.declare(Block::View(spec))
    }

    pub(crate) fn policy(self, spec: PolicySpec) -> Self {
        self.declare(Block::Policy(spec))
    }

    pub(crate) fn projection(self, spec: ProjectionSpec) -> Self {
        self.declare(Block::Projection(spec))
    }

    /// A stream, which one of the model's projections writes.
    pub(crate) fn stream(self, spec: StreamSpec) -> Self {
        self.declare(Block::Stream(spec))
    }

    pub(crate) fn decision(self, spec: DecisionSpec) -> Self {
        self.declare(Block::Decision(spec))
    }

    pub(crate) fn rewrite(self, spec: RewriteSpec) -> Self {
        self.declare(Block::Rewrite(spec))
    }

    pub(crate) fn compaction(self, spec: CompactionSpec) -> Self {
        self.declare(Block::Compaction(spec))
    }

    pub(crate) fn query(self, spec: QuerySpec) -> Self {
        self.declare(Block::Query(spec))
    }

    pub(crate) fn saga(self, spec: SagaSpec) -> Self {
        self.declare(Block::Saga(spec))
    }

    /// A model invariant: holds whenever nothing is left to react.
    pub(crate) fn invariant(
        self,
        name: impl Into<Name>,
        holds: Written<fn(&World<'_>) -> bool>,
    ) -> Self {
        self.model_rule(name, holds.source, ModelRuleKind::Invariant(Rc::new(holds.holds)))
    }

    /// A rule that holds once everything has run.
    pub(crate) fn eventually(
        self,
        name: impl Into<Name>,
        holds: Written<fn(&World<'_>) -> bool>,
    ) -> Self {
        self.model_rule(name, holds.source, ModelRuleKind::Eventually(Rc::new(holds.holds)))
    }

    /// A state some sequence of commands must reach.
    pub(crate) fn sometimes(
        self,
        name: impl Into<Name>,
        holds: Written<fn(&World<'_>) -> bool>,
    ) -> Self {
        self.model_rule(name, holds.source, ModelRuleKind::Sometimes(Rc::new(holds.holds)))
    }

    /// A relation over aggregates named by their keys.
    pub(crate) fn relation_over<F: Fn(&[Related<'_>]) -> bool + 'static>(
        self,
        name: impl Into<Name>,
        over: Vec<Key>,
        holds: Written<F>,
    ) -> Self {
        self.model_rule(
            name,
            holds.source,
            ModelRuleKind::Relation { over, holds: Rc::new(holds.holds) },
        )
    }

    fn model_rule(
        self,
        name: impl Into<Name>,
        source: Cow<'static, str>,
        kind: ModelRuleKind,
    ) -> Self {
        let id = RuleId::new(self.name.clone(), name.into());
        self.declare(Block::Rule(ModelRule { id, kind, source }))
    }

    /// A problem the declaration that lowers into this spec found itself,
    /// reported in its place among the others.
    pub(crate) fn refuse(self, problem: DefinitionProblem) -> Self {
        self.declare(Block::Refused(problem))
    }
}
