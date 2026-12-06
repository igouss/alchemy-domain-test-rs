//! A model: the aggregates, views, policies, projections, streams and sagas
//! of one bounded context, and the rules that hold across them. A
//! [`Model`] is declared with a [`ModelBuilder`] (from [`Model::builder`]),
//! which checks the declaration as it builds: each problem it finds is a
//! [`DefinitionProblem`] of the [`DefinitionError`] it refuses with. A
//! view, a policy and a projection list their sources in a [`ViewSources`],
//! a [`PolicySources`] and a [`ProjectionSources`] as they are declared.
//! Each run of the model builds
//! its handlers afresh over one [`Resources`]; [`Services`] are what a
//! command's middleware (or a story) provides; a model's rules read the
//! [`World`], and a relation is given an [`Instance`] of each aggregate it
//! is [`Over`].
//!
//! Every block is held as the dynamic layer's spec: a typed one is lowered
//! into its spec as it is declared ([`ModelBuilder`] wraps a
//! [`ModelSpec`](crate::dynamic::ModelSpec)), and its closures take the typed values back from the
//! [`Val`](crate::dynamic::Val)s the runtime hands them.

pub use crate::definition::{
    BlockKind, Consumer, Decider, DefinitionError, DefinitionProblem, MissingSource, NotInModel,
    OnAggregate,
};
pub use crate::policy::PolicySources;
pub use crate::projection::ProjectionSources;
pub use crate::resources::Resources;
pub use crate::view::ViewSources;
pub use builder::ModelBuilder;
pub use relation::{Instance, Over, Related};
pub use world::World;

mod builder;
mod relation;
mod world;

use crate::dynamic::{
    AggregateSpec, CompactionSpec, DecisionSpec, Key, Name, OperationSpec, Origin, PolicySpec,
    ProjectionSpec, QuerySpec, RewriteSpec, SagaSpec, ServiceKey, StreamSpec, ViewSpec,
};
use crate::verify::{RuleId, RuleKind};
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::rc::Rc;

/// What decides a command, by its place in the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DecidedBy {
    /// The command at `command` of the aggregate at `aggregate`.
    Aggregate { aggregate: usize, command: usize },
    /// The decision at its place.
    Decision(usize),
}

/// What decides a command, as a problem names it and as the runtime finds it.
pub(crate) struct Decides {
    pub decider: Decider,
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
    /// The rewrites that may run.
    pub rewrites: Vec<RewriteSpec>,
    pub compactions: Vec<CompactionSpec>,
    /// The external operations a model defined at run time calls: a typed
    /// one's type declares it.
    pub operations: Vec<OperationSpec>,
    pub rules: Vec<ModelRule>,
    /// Who consumes each origin's events: indexed once the model is built
    /// ([`index_consumers`](Self::index_consumers)).
    consumers: HashMap<Origin, Consumers>,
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

/// A rule that holds across the model: an invariant, a relation, an
/// `eventually` or a `sometimes`.
pub(crate) struct ModelRule {
    /// As reports name it: `Bank.ATransferCompletes`.
    pub id: RuleId,
    pub kind: RuleKind,
    pub holds: WorldRule,
    /// For a relation: the aggregates it is about, by name and type, which
    /// the model has to have. Empty for the other kinds.
    pub over: Vec<(Name, Option<TypeId>)>,
}

impl ModelDef {
    /// A model named `name` with nothing hosted yet.
    pub fn new(name: String) -> ModelDef {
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
            consumers: HashMap::new(),
        }
    }

    /// Index who consumes each origin's events, once everything is hosted.
    pub fn index_consumers(&mut self) {
        let mut consumers: HashMap<Origin, Consumers> = HashMap::new();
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

    /// Who consumes the events of `origin`.
    pub fn consumers(&self, origin: &Origin) -> &Consumers {
        const NONE: &Consumers = &Consumers {
            views: Vec::new(),
            projections: Vec::new(),
            policies: Vec::new(),
        };
        self.consumers.get(origin).unwrap_or(NONE)
    }

    pub fn aggregate(&self, name: &str) -> Option<&AggregateSpec> {
        self.aggregates.iter().find(|a| a.name == name)
    }
    /// The place of the aggregate of this name.
    pub fn aggregate_index(&self, name: &str) -> Option<usize> {
        self.aggregates.iter().position(|a| a.name == name)
    }
    pub fn view(&self, name: &str) -> Option<&ViewSpec> {
        self.views.iter().find(|v| v.name == name)
    }
    /// Whether a run keeps what a rewrite replays: every delivery to the
    /// views and projections, and every input each projection was given.
    /// Only a rewrite the model lists runs, so a model that lists none
    /// never reads them.
    pub fn keeps_journal(&self) -> bool {
        !self.rewrites.is_empty()
    }

    /// Whether a run keeps the first event each view key folded from each
    /// aggregate stream: only a compaction's roll-up reads it, and only a
    /// compaction the model lists runs.
    pub fn keeps_folds(&self) -> bool {
        !self.compactions.is_empty()
    }

    /// The model's rules of one kind, in the order they were declared.
    pub fn rules(&self, kind: RuleKind) -> impl Iterator<Item = &ModelRule> {
        self.rules.iter().filter(move |rule| rule.kind == kind)
    }

    /// The place among `blocks` (the model's of one kind, each with its name
    /// and the Rust type it was lowered from) of the one of this name that
    /// `key` finds, or why there is none: a type of the same name that is
    /// not the model's is not in it.
    fn find<T>(
        &self,
        kind: BlockKind,
        blocks: &[T],
        named: fn(&T) -> (&Name, Option<TypeId>),
        name: &str,
        key: &Key,
    ) -> Result<usize, NotInModel> {
        let at = (blocks.iter())
            .position(|block| *named(block).0 == name)
            .ok_or_else(|| self.absent(kind, name))?;
        let (found, ty) = named(&blocks[at]);
        if key.finds(found, ty) {
            Ok(at)
        } else {
            Err(self.other_type(kind, name))
        }
    }

    /// The place of the model's aggregate of this name and type, or why there is none.
    pub fn aggregate_of(&self, name: &str, key: &Key) -> Result<usize, NotInModel> {
        self.find(
            BlockKind::Aggregate,
            &self.aggregates,
            |spec| (&spec.name, spec.ty),
            name,
            key,
        )
    }

    /// The model's view of this name and type, or why there is none.
    pub fn view_of(&self, name: &str, key: &Key) -> Result<&ViewSpec, NotInModel> {
        let at = self.find(
            BlockKind::View,
            &self.views,
            |spec| (&spec.name, spec.ty),
            name,
            key,
        )?;
        Ok(&self.views[at])
    }

    /// The place of the model's saga of this name and type, or why there is none.
    pub fn saga_of(&self, name: &str, key: &Key) -> Result<usize, NotInModel> {
        self.find(
            BlockKind::Saga,
            &self.sagas,
            |spec| (&spec.name, spec.ty),
            name,
            key,
        )
    }

    /// The place of the model's query of this name and type, or why there is none.
    pub fn query_of(&self, name: &str, key: &Key) -> Result<usize, NotInModel> {
        self.find(
            BlockKind::Query,
            &self.queries,
            |spec| (&spec.name, spec.ty),
            name,
            key,
        )
    }

    /// The place of the model's stream of this name and type, or why there is none.
    pub fn stream_of(&self, name: &str, key: &Key) -> Result<usize, NotInModel> {
        self.find(
            BlockKind::Stream,
            &self.streams,
            |spec| (&spec.name, spec.ty),
            name,
            key,
        )
    }

    /// What decides a command (named `name`), or why nothing does.
    pub fn command(&self, key: &Key, name: &str) -> Result<DecidedBy, NotInModel> {
        self.commands
            .get(key)
            .map(|decides| decides.by)
            .ok_or_else(|| NotInModel::Undecided {
                model: self.name.clone(),
                command: Name::new(name),
            })
    }

    /// The model has no block of this kind and name.
    pub fn absent(&self, kind: BlockKind, name: &str) -> NotInModel {
        NotInModel::Absent {
            model: self.name.clone(),
            kind,
            name: Name::new(name),
        }
    }

    /// The model's block of this kind and name is of another type.
    fn other_type(&self, kind: BlockKind, name: &str) -> NotInModel {
        NotInModel::OtherType {
            model: self.name.clone(),
            kind,
            name: Name::new(name),
        }
    }
}

/// The services provided to commands, each by its key: a typed one by its type.
#[derive(Debug, Clone, Default)]
pub struct Services(Rc<HashMap<ServiceKey, Rc<dyn Any>>>);

impl Services {
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.service(&ServiceKey::of::<T>())
            .and_then(|value| value.downcast_ref::<T>())
    }

    /// The service provided under a key, whatever its type.
    #[must_use]
    pub fn service(&self, key: &ServiceKey) -> Option<&dyn Any> {
        self.0.get(key).map(|value| &**value)
    }

    /// Every service provided, with its key, in no particular order.
    pub fn services(&self) -> impl Iterator<Item = (&ServiceKey, &dyn Any)> {
        self.0.iter().map(|(key, value)| (key, &**value))
    }

    /// These services, with one more (replacing an earlier one of its type).
    #[must_use]
    pub fn with<T: 'static>(mut self, value: T) -> Self {
        self.insert(ServiceKey::of::<T>(), Rc::new(value));
        self
    }
    /// These services, with each of `over`'s (replacing one under its key).
    #[must_use]
    pub(crate) fn overlaid(mut self, over: &Services) -> Self {
        for (key, value) in over.0.iter() {
            self.insert(key.clone(), value.clone());
        }
        self
    }
    pub(crate) fn insert(&mut self, key: ServiceKey, value: Rc<dyn Any>) {
        Rc::make_mut(&mut self.0).insert(key, value);
    }
    pub(crate) fn remove(&mut self, key: &ServiceKey) {
        Rc::make_mut(&mut self.0).remove(key);
    }
}

/// A model, built and checked. Cheap to clone.
#[derive(Clone)]
pub struct Model(pub(crate) Rc<ModelDef>);

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Model").finish_non_exhaustive()
    }
}

impl Model {
    /// Start declaring a model.
    pub fn builder(name: impl Into<String>) -> ModelBuilder {
        ModelBuilder::new(name)
    }
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }
}
