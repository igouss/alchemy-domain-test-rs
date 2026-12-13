//! A model defined at run time: its blocks as specs, in the order they are
//! declared. Building it hosts each in turn and checks the whole: every
//! problem a typed model's declaration can have, a spec-built one can too.

mod checks;
mod hosting;
mod reach;

use super::{
    AggregateSpec, CompactionSpec, DecisionSpec, OperationRef, PolicySpec, ProjectionSpec,
    QuerySpec, RewriteSpec, SagaSpec, StreamSpec, Val, ViewSpec,
};
use crate::block::Name;
use crate::definition::DefinitionProblem;
use crate::model::{ModelRule, World, Written};
use crate::verify::{RuleId, RuleKind};
use std::any::TypeId;
use std::rc::Rc;

/// One instance a relation of a model defined at run time is given: its
/// id and its state.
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
    name: String,
    blocks: Vec<Block>,
    pub(super) operations: Vec<OperationRef>,
}

impl std::fmt::Debug for ModelSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelSpec").field("name", &self.name).finish_non_exhaustive()
    }
}

impl ModelSpec {
    /// A model named `name`, with nothing in it yet.
    pub(crate) fn new(name: impl Into<String>) -> ModelSpec {
        ModelSpec { name: name.into(), blocks: Vec::new(), operations: Vec::new() }
    }

    fn declare(mut self, block: Block) -> Self {
        self.blocks.push(block);
        self
    }

    /// An aggregate, with the commands it decides.
    pub(crate) fn aggregate(self, spec: AggregateSpec) -> Self {
        self.declare(Block::Aggregate(spec))
    }

    /// A view, with every source it folds.
    pub(crate) fn view(self, spec: ViewSpec) -> Self {
        self.declare(Block::View(spec))
    }

    /// A policy over the sources it lists.
    pub(crate) fn policy(self, spec: PolicySpec) -> Self {
        self.declare(Block::Policy(spec))
    }

    /// A projection over the sources it lists, writing its streams.
    pub(crate) fn projection(self, spec: ProjectionSpec) -> Self {
        self.declare(Block::Projection(spec))
    }

    /// A stream, which one of the model's projections writes.
    pub(crate) fn stream(self, spec: StreamSpec) -> Self {
        self.declare(Block::Stream(spec))
    }

    /// A decision: the command it decides reaches it.
    pub(crate) fn decision(self, spec: DecisionSpec) -> Self {
        self.declare(Block::Decision(spec))
    }

    /// A rewrite that may run on one of the model's aggregates.
    pub(crate) fn rewrite(self, spec: RewriteSpec) -> Self {
        self.declare(Block::Rewrite(spec))
    }

    /// A compaction of one of the model's aggregates.
    pub(crate) fn compaction(self, spec: CompactionSpec) -> Self {
        self.declare(Block::Compaction(spec))
    }

    /// A query.
    pub(crate) fn query(self, spec: QuerySpec) -> Self {
        self.declare(Block::Query(spec))
    }

    /// A saga.
    pub(crate) fn saga(self, spec: SagaSpec) -> Self {
        self.declare(Block::Saga(spec))
    }

    /// A rule of the model's over the whole model, of a kind: whenever
    /// nothing is left to react (an invariant), once everything has run
    /// (`eventually`), or reached by some sequence (`sometimes`).
    pub(crate) fn rule(
        self,
        kind: RuleKind,
        name: &str,
        holds: Written<fn(&World<'_>) -> bool>,
    ) -> Self {
        let id = RuleId::new(Name::new(&self.name), Name::new(name));
        let Written { source, holds } = holds;
        let over = Vec::new();
        self.declare(Block::Rule(ModelRule { id, kind, holds: Rc::new(holds), source, over }))
    }

    /// A rule that holds whenever nothing is left to react, written with
    /// [`rule!`](crate::rule).
    pub(crate) fn invariant(self, name: &str, holds: Written<fn(&World<'_>) -> bool>) -> Self {
        self.rule(RuleKind::ModelInvariant, name, holds)
    }

    /// A relation over aggregates named and, for typed ones, typed.
    pub(crate) fn relation_over<F: Fn(&[Related<'_>]) -> bool + 'static>(
        self,
        name: &str,
        over: Vec<(Name, Option<TypeId>)>,
        holds: Written<F>,
    ) -> Self {
        let aggregates = over.clone();
        let id = RuleId::new(Name::new(&self.name), Name::new(name));
        let Written { source, holds } = holds;
        self.declare(Block::Rule(ModelRule {
            id,
            kind: RuleKind::Relation,
            holds: Rc::new(move |world| world.every_choice(&aggregates, &holds)),
            source,
            over,
        }))
    }

    /// A rule that holds once every reaction and scheduled command has run.
    pub(crate) fn eventually(self, name: &str, holds: Written<fn(&World<'_>) -> bool>) -> Self {
        self.rule(RuleKind::Eventually, name, holds)
    }

    /// What some sequence of commands must reach.
    pub(crate) fn sometimes(self, name: &str, holds: Written<fn(&World<'_>) -> bool>) -> Self {
        self.rule(RuleKind::Sometimes, name, holds)
    }

    /// A problem the declaration that lowers into this spec found itself,
    /// reported in its place among the others.
    pub(crate) fn refuse(self, problem: DefinitionProblem) -> Self {
        self.declare(Block::Refused(problem))
    }
}
