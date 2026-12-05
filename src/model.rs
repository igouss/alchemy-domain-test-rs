//! A model: the aggregates, views, policies and sagas of one bounded
//! context, and the rules that hold across them.
//!
//! A model holds declarations of many types, so each keeps its typed part
//! behind a `dyn Any`, taken back by the code that names the type: a commit
//! on `A`, a start of `S`.

use crate::domain::{Aggregate, Folds, Policy, Ref, Saga, SagaStatus, Trigger, View};
use crate::runtime::{Effects, Inner, LocalFut, RunStatus, Stream};
use crate::time::Timestamp;
use crate::value::Opaque;
use crate::verify::RuleKind;
use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;

pub(crate) struct AggregateDef {
    pub name: &'static str,
    pub initial: fn() -> Box<dyn Opaque>,
    pub invariants: Vec<&'static str>,
    pub transitions: Vec<&'static str>,
}

/// Every key of every view, by the view's name.
pub(crate) type Views = BTreeMap<(&'static str, String), Box<dyn Opaque>>;

/// How a view folds one event of the aggregate `A`.
pub(crate) type FoldFn<A> = fn(&mut Views, &Ref<A>, &<A as Aggregate>::Event);

pub(crate) struct ViewDef {
    pub name: &'static str,
    /// A [`FoldFn`] of each aggregate the view folds, by the aggregate's name.
    pub sources: HashMap<&'static str, Box<dyn Any>>,
}

/// A policy, as a commit on its source `A` runs it.
pub(crate) struct PolicyRun<A: Aggregate> {
    pub reacts: fn(&A::Event) -> bool,
    pub react: Rc<dyn Fn(Effects, Trigger<A>) -> LocalFut>,
}

pub(crate) struct PolicyDef {
    pub name: &'static str,
    pub source: &'static str,
    /// A [`PolicyRun`] of the source.
    pub run: Box<dyn Any>,
}

/// A saga, as a start of `S` runs it.
pub(crate) type SagaStart<S> = Rc<dyn Fn(Effects, String, <S as Saga>::Input) -> LocalFut>;

pub(crate) struct SagaDef {
    pub name: &'static str,
    /// A [`SagaStart`] of the saga.
    pub start: Box<dyn Any>,
}

pub(crate) type WorldRule = Rc<dyn Fn(&World<'_>) -> bool>;

pub(crate) struct ModelDef {
    pub name: String,
    pub aggregates: Vec<Rc<AggregateDef>>,
    pub views: Vec<Rc<ViewDef>>,
    pub policies: Vec<Rc<PolicyDef>>,
    pub sagas: Vec<Rc<SagaDef>>,
    pub rules: Vec<ModelRule>,
}

/// A rule that holds across the model: an invariant, an `eventually` or a `sometimes`.
pub(crate) struct ModelRule {
    pub name: String,
    pub kind: RuleKind,
    pub holds: WorldRule,
}

impl ModelDef {
    pub fn aggregate(&self, name: &str) -> Option<Rc<AggregateDef>> {
        self.aggregates.iter().find(|a| a.name == name).cloned()
    }
    pub fn view(&self, name: &str) -> Option<Rc<ViewDef>> {
        self.views.iter().find(|v| v.name == name).cloned()
    }
    pub fn saga(&self, name: &str) -> Option<Rc<SagaDef>> {
        self.sagas.iter().find(|s| s.name == name).cloned()
    }
    /// The model's rules of one kind, in the order they were declared.
    pub fn rules(&self, kind: RuleKind) -> impl Iterator<Item = &ModelRule> {
        self.rules.iter().filter(move |rule| rule.kind == kind)
    }
    /// An aggregate of the model, or why it is not one.
    pub fn defined(&self, aggregate: &str) -> Result<Rc<AggregateDef>, String> {
        self.aggregate(aggregate)
            .ok_or_else(|| format!("the model {} has no aggregate {aggregate}", self.name))
    }
}

/// Every problem in a model's declaration.
#[derive(Clone, Debug)]
pub struct DefinitionError {
    pub model: String,
    pub problems: Vec<String>,
}

impl fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the model {} is not well defined:", self.model)?;
        for problem in &self.problems {
            write!(f, "\n  - {problem}")?;
        }
        Ok(())
    }
}
impl std::error::Error for DefinitionError {}

/// A model, built and checked. Cheap to clone.
#[derive(Clone)]
pub struct Model(pub(crate) Rc<ModelDef>);

impl Model {
    /// Start declaring a model.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(name: impl Into<String>) -> ModelBuilder {
        ModelBuilder {
            def: ModelDef {
                name: name.into(),
                aggregates: Vec::new(),
                views: Vec::new(),
                policies: Vec::new(),
                sagas: Vec::new(),
                rules: Vec::new(),
            },
            problems: Vec::new(),
        }
    }
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }
}

/// A model being declared. `build` checks the declaration.
#[must_use = "a model is declared for nothing until it is built: end it with .build()"]
pub struct ModelBuilder {
    def: ModelDef,
    problems: Vec<String>,
}

fn initial<S: Opaque + Default + 'static>() -> Box<dyn Opaque> {
    Box::new(S::default())
}

fn fold_into<V: Folds<A>, A: Aggregate>(views: &mut Views, source: &Ref<A>, event: &A::Event) {
    for key in V::keys(source, event) {
        let state = views
            .entry((V::NAME, key))
            .or_insert_with(initial::<V::State>);
        let state = (**state)
            .as_any_mut()
            .downcast_mut::<V::State>()
            .unwrap_or_else(|| panic!("two views are named {}", V::NAME));
        *state = V::fold(std::mem::take(state), source, event);
    }
}

/// Where a saga run is, from what the runtime keeps of it.
pub(crate) fn saga_status<S: Saga>(run: Option<&RunStatus>) -> SagaStatus<S::Output, S::Rejection> {
    match run {
        None => SagaStatus::NotStarted,
        Some(RunStatus::Running) => SagaStatus::Running,
        Some(RunStatus::Ended(result)) => {
            match result
                .downcast_ref::<Result<S::Output, S::Rejection>>()
                .unwrap_or_else(|| panic!("two sagas are named {}", S::NAME))
            {
                Ok(output) => SagaStatus::Completed(output.clone()),
                Err(rejection) => SagaStatus::Rejected(rejection.clone()),
            }
        }
        Some(RunStatus::Died(_)) => SagaStatus::Died,
    }
}

impl ModelBuilder {
    /// An aggregate of the model.
    pub fn aggregate<A: Aggregate>(mut self) -> Self {
        if A::NAME.is_empty() || A::NAME.contains('/') {
            self.problems.push(format!(
                "the aggregate name {:?} is empty or holds a '/'",
                A::NAME
            ));
        }
        if self.def.aggregate(A::NAME).is_some() {
            self.problems
                .push(format!("two aggregates are named {}", A::NAME));
            return self;
        }
        let invariants: Vec<&'static str> = A::invariants().iter().map(|rule| rule.name).collect();
        let transitions: Vec<&'static str> =
            A::transitions().iter().map(|rule| rule.name).collect();
        for (i, rule) in invariants.iter().enumerate() {
            if invariants[..i].contains(rule) {
                self.problems
                    .push(format!("{} has two invariants named {rule}", A::NAME));
            }
        }
        for (i, rule) in transitions.iter().enumerate() {
            if transitions[..i].contains(rule) || invariants.contains(rule) {
                self.problems
                    .push(format!("{} has two rules named {rule}", A::NAME));
            }
        }
        self.def.aggregates.push(Rc::new(AggregateDef {
            name: A::NAME,
            initial: initial::<A::State>,
            invariants,
            transitions,
        }));
        self
    }

    /// A view, folding one aggregate's events. Call it once per aggregate the view folds.
    ///
    /// # Panics
    /// Never when it is declared; a story panics later if two views share a name.
    pub fn view<V: Folds<A>, A: Aggregate>(mut self) -> Self {
        let fold: Box<dyn Any> = Box::new(fold_into::<V, A> as FoldFn<A>);
        if let Some(at) = self.def.views.iter().position(|v| v.name == V::NAME) {
            let view = Rc::get_mut(&mut self.def.views[at]).expect("a model being built");
            if view.sources.insert(A::NAME, fold).is_some() {
                self.problems
                    .push(format!("the view {} folds {} twice", V::NAME, A::NAME));
            }
        } else {
            self.def.views.push(Rc::new(ViewDef {
                name: V::NAME,
                sources: HashMap::from([(A::NAME, fold)]),
            }));
        }
        self
    }

    /// A policy, with whatever it holds (its ports and adapters).
    pub fn policy<P: Policy>(mut self, policy: P) -> Self {
        if self.def.policies.iter().any(|p| p.name == P::NAME) {
            self.problems
                .push(format!("two policies are named {}", P::NAME));
            return self;
        }
        let policy = Rc::new(policy);
        self.def.policies.push(Rc::new(PolicyDef {
            name: P::NAME,
            source: <P::Source as Aggregate>::NAME,
            run: Box::new(PolicyRun::<P::Source> {
                reacts: P::reacts_to,
                react: Rc::new(move |cx, trigger| {
                    let policy = policy.clone();
                    Box::pin(async move { policy.react(cx, trigger).await })
                }),
            }),
        }));
        self
    }

    /// A saga, with whatever it holds.
    pub fn saga<S: Saga>(mut self, saga: S) -> Self {
        if self.def.sagas.iter().any(|s| s.name == S::NAME) {
            self.problems
                .push(format!("two sagas are named {}", S::NAME));
            return self;
        }
        let saga = Rc::new(saga);
        let start: SagaStart<S> = Rc::new(move |cx, key, input| {
            let saga = saga.clone();
            Box::pin(async move {
                let rt = cx.runtime();
                let result: Result<S::Output, S::Rejection> =
                    saga.run(cx, key.clone(), input).await;
                rt.borrow_mut().sagas.insert(
                    (S::NAME.to_string(), key),
                    RunStatus::Ended(Rc::new(result)),
                );
            })
        });
        self.def.sagas.push(Rc::new(SagaDef {
            name: S::NAME,
            start: Box::new(start),
        }));
        self
    }

    fn rule(
        mut self,
        kind: RuleKind,
        name: &str,
        holds: impl Fn(&World<'_>) -> bool + 'static,
    ) -> Self {
        if self.def.rules.iter().any(|other| other.name == name) {
            self.problems
                .push(format!("two of the model's rules are named {name}"));
        }
        self.def.rules.push(ModelRule {
            name: name.to_string(),
            kind,
            holds: Rc::new(holds),
        });
        self
    }

    /// A rule that holds whenever nothing is left to react.
    pub fn invariant(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.rule(RuleKind::ModelInvariant, name, holds)
    }

    /// A rule that holds once every reaction and scheduled command has run.
    pub fn eventually(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.rule(RuleKind::Eventually, name, holds)
    }

    /// What some sequence of commands must reach: a model that refuses everything fails it.
    pub fn sometimes(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.rule(RuleKind::Sometimes, name, holds)
    }

    /// Check the declaration: every problem in it, or the model.
    ///
    /// # Errors
    /// Every problem found in the declaration.
    pub fn build(mut self) -> Result<Model, DefinitionError> {
        if self.def.name.is_empty() {
            self.problems.push("the model has no name".to_string());
        }
        for view in &self.def.views {
            for source in view.sources.keys() {
                if self.def.aggregate(source).is_none() {
                    self.problems.push(format!(
                        "the view {} folds {source}, which is not an aggregate of the model",
                        view.name
                    ));
                }
            }
        }
        for policy in &self.def.policies {
            if self.def.aggregate(policy.source).is_none() {
                self.problems.push(format!(
                    "the policy {} reacts to {}, which is not an aggregate of the model",
                    policy.name, policy.source
                ));
            }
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

/// The whole model at one moment, as a model's rule reads it.
pub struct World<'a> {
    pub(crate) inner: &'a Inner,
}

impl<'a> World<'a> {
    /// Every instance of an aggregate that recorded something, in the order each first did.
    pub fn instances<A: Aggregate>(&self) -> impl Iterator<Item = (Ref<A>, &'a A::State)> + 'a {
        self.inner
            .streams
            .iter()
            .filter_map(|stream| stream.as_any().downcast_ref::<Stream<A>>())
            .map(|stream| (Ref::new(stream.id.clone()), &stream.state))
    }

    /// One instance's state: the initial state when it recorded nothing.
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        self.inner.state_of::<A>(instance.id())
    }

    /// One key of a view, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, key: &str) -> Option<&'a V::State> {
        self.inner
            .views
            .get(&(V::NAME, key.to_string()))
            .and_then(|state| state.as_any().downcast_ref::<V::State>())
    }

    /// Every key of a view, in key order.
    pub fn views<V: View>(&self) -> impl Iterator<Item = (&'a str, &'a V::State)> + 'a {
        self.inner
            .views
            .iter()
            .filter(|((name, _), _)| *name == V::NAME)
            .filter_map(|((_, key), state)| {
                Some((key.as_str(), state.as_any().downcast_ref::<V::State>()?))
            })
    }

    /// Where a saga run is.
    #[must_use]
    pub fn saga<S: Saga>(&self, key: &str) -> SagaStatus<S::Output, S::Rejection> {
        saga_status::<S>(
            self.inner
                .sagas
                .get(&(S::NAME.to_string(), key.to_string())),
        )
    }

    /// The time on the model's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        Timestamp(self.inner.now)
    }
}
