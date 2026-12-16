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
pub use world::World;
pub use written::Written;

#[cfg(feature = "wasm")]
mod binding;
pub(crate) mod builder;
mod relation;
mod world;
mod written;

use crate::block::{Name, Origin};
use crate::context::ContextKey;
use crate::dynamic::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, OperationRef, PolicySpec, ProjectionSpec,
    QuerySpec, RewriteSpec, SagaSpec, StreamSpec, ViewSpec,
};
use crate::runtime::Inner;
use crate::verify::{RuleId, RuleKind};
use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::cell::Cell;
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

pub(crate) struct ModelDef {
    pub name: String,
    pub aggregates: Vec<AggregateSpec>,
    pub views: Vec<ViewSpec>,
    pub policies: Vec<PolicySpec>,
    pub projections: Vec<ProjectionSpec>,
    pub streams: Vec<StreamSpec>,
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
    /// Who consumes each origin's events: indexed once the model is built
    /// ([`index_consumers`](Self::index_consumers)).
    consumers: crate::runtime::FastMap<Origin, Consumers>,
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

/// A rule that holds across the model.
pub(crate) struct ModelRule {
    /// As reports name it: `Bank.AnAccountHoldsMoney`.
    pub id: RuleId,
    pub kind: RuleKind,
    pub holds: WorldRule,
    /// Its text, which a lock keeps.
    pub source: Cow<'static, str>,
    /// For a relation: the aggregates it is about, by name and type, which
    /// the model has to have. Empty for the other kinds.
    pub over: Vec<(Name, Option<TypeId>)>,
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
    /// Whether it holds of the model as `inner` stands.
    pub(crate) fn holds_in(&self, model: &ModelDef, inner: &Inner) -> Result<bool, Misread> {
        let misread = Cell::new(None);
        let held = (self.holds)(&inner.world(model, &misread));
        match misread.take() {
            Some(why) => Err(Misread { rule: self.id.clone(), why }),
            None => Ok(held),
        }
    }

    /// What is wrong when it does not hold, as `Verify` says it.
    pub(crate) fn unheld(&self) -> &'static str {
        if self.kind == RuleKind::Eventually {
            "it does not hold once everything has run"
        } else {
            "it does not hold with nothing left to react"
        }
    }
}

impl ModelDef {
    pub(crate) fn new(name: String) -> ModelDef {
        ModelDef {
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
            consumers: crate::runtime::FastMap::default(),
        }
    }

    /// Index who consumes each origin's events, once everything is hosted.
    pub(crate) fn index_consumers(&mut self) {
        let mut consumers: crate::runtime::FastMap<Origin, Consumers> =
            crate::runtime::FastMap::default();
        for (v, view) in self.views.iter().enumerate() {
            for (s, source) in view.sources.iter().enumerate() {
                let of = consumers.entry(source.origin.clone()).or_default();
                of.views.push((v, s));
            }
        }
        for (p, projection) in self.projections.iter().enumerate() {
            for (s, source) in projection.sources.iter().enumerate() {
                let of = consumers.entry(source.origin.clone()).or_default();
                of.projections.push((p, s));
            }
        }
        for (p, policy) in self.policies.iter().enumerate() {
            for (s, source) in policy.sources.iter().enumerate() {
                let of = consumers.entry(source.origin.clone()).or_default();
                of.policies.push((p, s));
            }
        }
        self.consumers = consumers;
    }

    pub(crate) fn consumers(&self, origin: &Origin) -> &Consumers {
        const NONE: &Consumers =
            &Consumers { views: Vec::new(), projections: Vec::new(), policies: Vec::new() };
        self.consumers.get(origin).unwrap_or(NONE)
    }

    pub(crate) fn aggregate(&self, name: &str) -> Option<&AggregateSpec> {
        self.aggregates.iter().find(|a| a.name == name)
    }
    pub(crate) fn aggregate_index(&self, name: &str) -> Option<usize> {
        self.aggregates.iter().position(|a| a.name == name)
    }
    pub(crate) fn view(&self, name: &str) -> Option<&ViewSpec> {
        self.views.iter().find(|v| v.name == name)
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
        self.rules.iter().filter(move |rule| rule.kind == kind)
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
        let own = self.rules.iter().map(|rule| (&rule.id, rule.kind, &*rule.source));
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
        let at = (blocks.iter())
            .position(|block| *named(block).0 == key.name)
            .ok_or_else(|| self.absent(kind, &key.name))?;
        if named(&blocks[at]).1 == key.ty { Ok(at) } else { Err(self.other_type(kind, &key.name)) }
    }

    pub(crate) fn aggregate_of(&self, key: &Key) -> Result<usize, NotInModel> {
        self.find(BlockKind::Aggregate, &self.aggregates, |a| (&a.name, a.ty), key)
    }

    pub(crate) fn view_of(&self, key: &Key) -> Result<&ViewSpec, NotInModel> {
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
            command: key.name.clone(),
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

/// The services provided to commands, each by its key: a typed one by its type.
/// See [the driver module's example](crate::driver#examples), whose app is given them.
#[derive(Debug, Clone, Default)]
pub struct Services(Rc<HashMap<Key, Rc<dyn Any>>>);

impl Services {
    /// The service of type `T`, if one was provided.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.service(&Key::service::<T>()).and_then(|value| value.downcast_ref::<T>())
    }

    #[must_use]
    pub(crate) fn service(&self, key: &Key) -> Option<&dyn Any> {
        self.0.get(key).map(|value| &**value)
    }

    pub(crate) fn only(&self, keep: impl Fn(&Key) -> bool) -> Services {
        let kept = self.0.iter().filter(|(key, _)| keep(key));
        Services(Rc::new(kept.map(|(key, value)| (key.clone(), value.clone())).collect()))
    }

    /// These services, with one more (replacing an earlier one of its type).
    #[must_use]
    pub fn with<T: 'static>(self, value: T) -> Self {
        self.with_shared(Rc::new(value))
    }

    /// The same, for a value shared with whoever else holds it.
    #[must_use]
    pub fn with_shared<T: 'static>(mut self, value: Rc<T>) -> Self {
        self.insert(Key::service::<T>(), value);
        self
    }
    #[must_use]
    pub(crate) fn overlaid(mut self, over: &Services) -> Self {
        for (key, value) in over.0.iter() {
            self.insert(key.clone(), value.clone());
        }
        self
    }
    pub(crate) fn insert(&mut self, key: Key, value: Rc<dyn Any>) {
        Rc::make_mut(&mut self.0).insert(key, value);
    }
}
