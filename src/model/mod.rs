//! A model: the aggregates, views, policies, projections, streams and sagas
//! of one bounded context, and the rules that hold across them. A
//! [`Model`](crate::Model) is declared with a [`ModelBuilder`] (from
//! [`Model::builder`](crate::Model::builder)), which checks the declaration as it
//! builds: each problem it finds is a [`DefinitionProblem`] of the
//! [`DefinitionError`](crate::DefinitionError) it refuses with. Each run of the model builds
//! its handlers afresh over one [`Resources`].
//!
//! # Examples
//!
//! A model with rules across its instances, which read the [`World`] and an [`Instance`] of each
//! aggregate a relation names, and a declaration it refuses:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::model::{BlockKind, BlockRef, Consumer, DefinitionProblem, Instance};
//! # use alchemy_domain_test::model::{MissingSource, ModelBuilder, NotInModel, OnAggregate, World};
//! # use bank_domain::*;
//! /// The rules the bank keeps across its instances, added to its blocks.
//! fn kept_by(blocks: ModelBuilder) -> ModelBuilder {
//!     blocks
//!         .invariant(
//!             "NoAccountOverdrawn",
//!             rule!(|bank: &World<'_>| bank.instances(Account).all(|(_, state)| match state {
//!                 AccountState::Open(open) => open.balance >= 0,
//!                 AccountState::Unopened | AccountState::Closed => true,
//!             })),
//!         )
//!         .relation(
//!             "AClaimedNameBelongsToItsCustomer",
//!             (Customer, UsernameClaim),
//!             rule!(|(customer, claim): (Instance<'_, Customer>, Instance<'_, UsernameClaim>)| {
//!                 match claim.state {
//!                     ClaimState::Claimed { customer_id } if customer_id == customer.id() => {
//!                         matches!(customer.state, CustomerState::Registered { username, .. }
//!                             if username == claim.id())
//!                     }
//!                     _ => true,
//!                 }
//!             }),
//!         )
//! }
//!
//! let blocks = Model::builder("Bank").aggregate(Account).aggregate(Customer).aggregate(UsernameClaim);
//! assert!(kept_by(blocks).build().is_ok());
//!
//! // Every problem of a declaration at once: an aggregate listed twice, a view of an aggregate the
//! // model does not hold, and a decision that reads one it does not hold.
//! let refused: DefinitionError = Model::builder("Bank")
//!     .aggregate(Customer)
//!     .aggregate(Customer)
//!     .view(LargeMovements)
//!     .decision(Registration)
//!     .build()
//!     .unwrap_err();
//! assert_eq!(refused.model, "Bank");
//! let [twice, view, decision] = &refused.problems[..] else { panic!("{refused}") };
//! assert!(matches!(twice, DefinitionProblem::Duplicate(BlockRef { kind: BlockKind::Aggregate, name })
//!     if name == "Customer"));
//! assert!(matches!(view, DefinitionProblem::MissingSource {
//!     consumer: BlockRef { kind: Consumer::View, name: view },
//!     missing: MissingSource::NoAggregate(aggregate),
//! } if view == "LargeMovements" && aggregate == "Account"));
//! assert!(matches!(decision, DefinitionProblem::Unhosted {
//!     by: BlockRef { kind: OnAggregate::Decision, name: command },
//!     why: NotInModel::Absent { block: BlockRef { kind: BlockKind::Aggregate, name }, .. },
//! } if command == "RegisterCustomer" && name == "UsernameClaim"));
//! ```

pub use crate::definition::{
    BlockKind, BlockRef, Consumer, Decider, DefinitionProblem, MissingSource, NotInModel,
    OnAggregate,
};
pub use crate::resources::Resources;
pub use builder::ModelBuilder;
pub use relation::Instance;
pub(crate) use relation::Over;
pub use services::Services;
pub use world::World;
pub use written::Written;

#[cfg(feature = "wasm")]
mod binding;
pub(crate) mod builder;
mod relation;
mod services;
mod world;
mod written;

use crate::Timestamp;
use crate::block::{Name, Origin};
use crate::context::ContextKey;
use crate::dynamic::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, OperationRef, PolicySpec, ProjectionSpec,
    QuerySpec, Related, RewriteSpec, SagaSpec, StreamDef, ViewDef,
};
use crate::runtime::Inner;
use crate::verify::{RuleId, RuleKind};
use std::any::TypeId;
use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

/// What decides a command, by its place in the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DecidedBy {
    /// The command at `command` of the aggregate at `aggregate`.
    Aggregate {
        aggregate: usize,
        command: usize,
    },
    Decision(usize),
}

/// What decides a command, as a problem names it and as the runtime finds it.
pub(crate) struct Decides {
    pub decider: BlockRef<Decider>,
    pub by: DecidedBy,
}

pub(crate) type WorldRule = Rc<dyn Fn(&World<'_>) -> bool>;
pub(crate) type RelationRule = Rc<dyn Fn(&[Related<'_>]) -> bool>;

pub(crate) struct ModelDef {
    pub name: Name,
    pub aggregates: Vec<AggregateSpec>,
    pub views: Vec<ViewDef>,
    pub policies: Vec<PolicySpec>,
    pub projections: Vec<ProjectionSpec>,
    pub streams: Vec<StreamDef>,
    pub queries: Vec<QuerySpec>,
    pub decisions: Vec<DecisionSpec>,
    /// What decides each command, by its type or (for one defined at run
    /// time) its name: an aggregate that lists it, or a decision.
    pub commands: HashMap<Key, Decides>,
    pub sagas: Vec<SagaSpec>,
    pub rewrites: Vec<RewriteSpec>,
    pub compactions: Vec<CompactionSpec>,
    /// The external operations a model defined at run time calls: a typed
    /// one's type declares it.
    pub operations: Vec<OperationRef>,
    pub rules: Vec<ModelRule>,
    /// Who consumes each origin's events, indexed when the model is constructed.
    consumers: crate::runtime::FastMap<Origin, Consumers>,
}

/// The checked blocks a built [`ModelDef`] is constructed from.
pub(crate) struct ModelParts {
    pub name: Name,
    pub aggregates: Vec<AggregateSpec>,
    pub views: Vec<ViewDef>,
    pub policies: Vec<PolicySpec>,
    pub projections: Vec<ProjectionSpec>,
    pub streams: Vec<StreamDef>,
    pub queries: Vec<QuerySpec>,
    pub decisions: Vec<DecisionSpec>,
    pub commands: HashMap<Key, Decides>,
    pub sagas: Vec<SagaSpec>,
    pub rewrites: Vec<RewriteSpec>,
    pub compactions: Vec<CompactionSpec>,
    pub operations: Vec<OperationRef>,
    pub rules: Vec<ModelRule>,
}

/// Who consumes one origin's events: each view, projection and policy that
/// has it as a source, by the consumer's place in the model and the
/// source's place in it, in the order the model declares them.
#[derive(Default)]
pub(crate) struct Consumers {
    pub views: Vec<(usize, usize)>,
    pub projections: Vec<(usize, usize)>,
    pub policies: Vec<(usize, usize)>,
}

/// What kind of model-level rule a [`ModelRule`] is, with its predicate.
pub(crate) enum ModelRuleKind {
    Invariant(WorldRule),
    Eventually(WorldRule),
    Sometimes(WorldRule),
    Relation { over: Vec<Key>, holds: RelationRule },
}

/// A rule that holds across the model.
pub(crate) struct ModelRule {
    /// As reports name it: `Bank.AnAccountHoldsMoney`.
    pub id: RuleId,
    pub kind: ModelRuleKind,
    /// Its text, which a lock keeps.
    pub source: Cow<'static, str>,
}

/// A rule of the model that read what the model does not hold: a defect of the rule.
pub(crate) struct Misread {
    rule: RuleId,
    why: NotInModel,
}

impl fmt::Display for Misread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the rule {} read what the model does not hold: {}", self.rule, self.why)
    }
}

impl ModelRule {
    pub(crate) fn rule_kind(&self) -> RuleKind {
        match &self.kind {
            ModelRuleKind::Invariant(_) => RuleKind::ModelInvariant,
            ModelRuleKind::Eventually(_) => RuleKind::Eventually,
            ModelRuleKind::Sometimes(_) => RuleKind::Sometimes,
            ModelRuleKind::Relation { .. } => RuleKind::Relation,
        }
    }

    pub(crate) fn over(&self) -> &[Key] {
        match &self.kind {
            ModelRuleKind::Relation { over, .. } => over,
            _ => &[],
        }
    }

    /// Whether it holds of the model as `inner` stands.
    pub(crate) fn holds_in(
        &self,
        model: &ModelDef,
        inner: &Inner,
        now: Timestamp,
    ) -> Result<bool, Misread> {
        let misread = OnceCell::new();
        let world = inner.world(model, now, &misread);
        let held = match &self.kind {
            ModelRuleKind::Invariant(holds)
            | ModelRuleKind::Eventually(holds)
            | ModelRuleKind::Sometimes(holds) => holds(&world),
            ModelRuleKind::Relation { over, holds } => world.every_choice(over, holds.as_ref()),
        };
        match misread.into_inner() {
            Some(why) => Err(Misread { rule: self.id.clone(), why }),
            None => Ok(held),
        }
    }

    /// What is wrong when it does not hold, as `Verify` says it.
    pub(crate) fn unheld(&self) -> &'static str {
        if matches!(self.kind, ModelRuleKind::Eventually(_)) {
            "it does not hold once everything has run"
        } else {
            "it does not hold with nothing left to react"
        }
    }
}

impl ModelDef {
    /// Construct a checked model, indexing who consumes each origin's events.
    pub(crate) fn new(parts: ModelParts) -> ModelDef {
        let mut consumers: crate::runtime::FastMap<Origin, Consumers> =
            crate::runtime::FastMap::default();
        for (v, view) in parts.views.iter().enumerate() {
            for (s, source) in view.sources.iter().enumerate() {
                consumers.entry(source.origin.clone()).or_default().views.push((v, s));
            }
        }
        for (p, projection) in parts.projections.iter().enumerate() {
            for (s, source) in projection.sources.iter().enumerate() {
                consumers.entry(source.origin.clone()).or_default().projections.push((p, s));
            }
        }
        for (p, policy) in parts.policies.iter().enumerate() {
            for (s, source) in policy.sources.iter().enumerate() {
                consumers.entry(source.origin.clone()).or_default().policies.push((p, s));
            }
        }
        ModelDef {
            name: parts.name,
            aggregates: parts.aggregates,
            views: parts.views,
            policies: parts.policies,
            projections: parts.projections,
            streams: parts.streams,
            queries: parts.queries,
            decisions: parts.decisions,
            commands: parts.commands,
            sagas: parts.sagas,
            rewrites: parts.rewrites,
            compactions: parts.compactions,
            operations: parts.operations,
            rules: parts.rules,
            consumers,
        }
    }

    pub(crate) fn consumers(&self, origin: &Origin) -> &Consumers {
        const NONE: &Consumers =
            &Consumers { views: Vec::new(), projections: Vec::new(), policies: Vec::new() };
        self.consumers.get(origin).unwrap_or(NONE)
    }

    pub(crate) fn aggregate_index(&self, name: &str) -> Option<usize> {
        self.aggregates.iter().position(|a| a.name == name)
    }

    /// Whether a run keeps what a rewrite replays: every delivery to the
    /// views and projections, and every input each projection was given.
    /// Only a rewrite the model lists runs, so a model that lists none
    /// never reads them.
    pub(crate) fn keeps_journal(&self) -> bool {
        !self.rewrites.is_empty()
    }

    /// Whether a run keeps the first event each view key folded from each
    /// aggregate stream: only a compaction's roll-up reads it, and only a
    /// compaction the model lists runs.
    pub(crate) fn keeps_folds(&self) -> bool {
        !self.compactions.is_empty()
    }

    /// The model's rules of one kind, in the order they were declared.
    pub(crate) fn rules(&self, kind: RuleKind) -> impl Iterator<Item = &ModelRule> {
        self.rules.iter().filter(move |rule| rule.rule_kind() == kind)
    }

    /// Every rule, as it is written: its id, its kind and its text. Each aggregate's
    /// invariants and transitions, each decision's transitions, and the model's own rules.
    pub(crate) fn written(&self) -> impl Iterator<Item = (&RuleId, RuleKind, &str)> {
        let aggregates = self.aggregates.iter().flat_map(|aggregate| {
            let invariants = (aggregate.invariants.iter())
                .map(|rule| (&rule.id, RuleKind::Invariant, &*rule.source));
            let transitions = (aggregate.transitions.iter())
                .map(|rule| (&rule.id, RuleKind::Transition, &*rule.source));
            invariants.chain(transitions)
        });
        let decisions = self.decisions.iter().flat_map(|decision| {
            (decision.transitions.iter())
                .map(|rule| (&rule.id, RuleKind::DecisionTransition, &*rule.source))
        });
        let own = self.rules.iter().map(|rule| (&rule.id, rule.rule_kind(), &*rule.source));
        aggregates.chain(decisions).chain(own)
    }

    /// The place among `blocks` (the model's of one kind, each with its name
    /// and the Rust type it was lowered from) of the one `key` finds, or why
    /// there is none: a type of the same name that is not the model's is not in it.
    fn find<T>(
        &self,
        kind: BlockKind,
        blocks: &[T],
        named: fn(&T) -> (&Name, Option<TypeId>),
        key: &Key,
    ) -> Result<usize, NotInModel> {
        let name = key.name();
        let at = (blocks.iter())
            .position(|block| *named(block).0 == *name)
            .ok_or_else(|| self.absent(kind, name))?;
        if named(&blocks[at]).1 == key.ty() { Ok(at) } else { Err(self.other_type(kind, name)) }
    }

    pub(crate) fn aggregate_of(&self, key: &Key) -> Result<usize, NotInModel> {
        self.find(BlockKind::Aggregate, &self.aggregates, |a| (&a.name, a.ty), key)
    }

    pub(crate) fn view_of(&self, key: &Key) -> Result<&ViewDef, NotInModel> {
        Ok(&self.views[self.view_at(key)?])
    }

    pub(crate) fn view_at(&self, key: &Key) -> Result<usize, NotInModel> {
        self.find(BlockKind::View, &self.views, |v| (&v.name, v.ty), key)
    }

    pub(crate) fn saga_of(&self, key: &Key) -> Result<usize, NotInModel> {
        self.find(BlockKind::Saga, &self.sagas, |s| (&s.name, s.ty), key)
    }

    pub(crate) fn query_of(&self, key: &Key) -> Result<usize, NotInModel> {
        self.find(BlockKind::Query, &self.queries, |q| (&q.name, q.ty), key)
    }

    pub(crate) fn stream_of(&self, key: &Key) -> Result<usize, NotInModel> {
        self.find(BlockKind::Stream, &self.streams, |s| (&s.name, s.ty), key)
    }

    pub(crate) fn command(&self, key: &Key) -> Result<DecidedBy, NotInModel> {
        self.commands.get(key).map(|decides| decides.by).ok_or_else(|| NotInModel::Undecided {
            model: self.name.clone(),
            command: key.name().clone(),
        })
    }

    /// The request contexts the command under `key` declares: none for one
    /// nothing in the model decides.
    pub(crate) fn context_of(&self, key: &Key) -> &[ContextKey] {
        match self.command(key) {
            Ok(DecidedBy::Aggregate { aggregate, command }) => {
                &self.aggregates[aggregate].commands[command].declares.context
            }
            Ok(DecidedBy::Decision(at)) => &self.decisions[at].declares.context,
            Err(_) => &[],
        }
    }

    pub(crate) fn absent(&self, kind: BlockKind, name: &str) -> NotInModel {
        NotInModel::Absent {
            model: self.name.clone(),
            block: BlockRef::new(kind, &Name::new(name)),
        }
    }

    fn other_type(&self, kind: BlockKind, name: &str) -> NotInModel {
        NotInModel::OtherType {
            model: self.name.clone(),
            block: BlockRef::new(kind, &Name::new(name)),
        }
    }
}
