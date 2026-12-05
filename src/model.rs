//! A model: the aggregates, views, policies and sagas of one bounded
//! context, and the rules that hold across them.

use crate::domain::{Aggregate, Folds, Policy, Ref, Saga, Trigger, View};
use crate::runtime::{Effects, Inner, LocalFut, RunStatus};
use crate::time::Timestamp;
use crate::value::to_json;
use serde_json::Value;
use std::any::Any;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

pub(crate) struct AggregateDef {
    pub name: &'static str,
    pub initial: fn() -> Box<dyn Any>,
    pub clone_state: fn(&dyn Any) -> Box<dyn Any>,
    pub state_json: fn(&dyn Any) -> Value,
    pub apply: fn(&mut Box<dyn Any>, &dyn Any),
    pub invariants: Vec<(&'static str, Box<dyn Fn(&dyn Any) -> bool>)>,
    pub transitions: Vec<(&'static str, Box<dyn Fn(&dyn Any, &dyn Any) -> bool>)>,
}

pub(crate) struct ViewSource {
    pub keys: fn(&str, &dyn Any) -> Vec<String>,
    pub fold: fn(&mut Box<dyn Any>, &str, &dyn Any),
}

pub(crate) struct ViewDef {
    pub name: &'static str,
    pub initial: fn() -> Box<dyn Any>,
    pub state_json: fn(&dyn Any) -> Value,
    pub sources: HashMap<&'static str, ViewSource>,
}

pub(crate) type PolicyRun = Rc<dyn Fn(Effects, String, Rc<dyn Any>, u64, Timestamp) -> LocalFut>;

pub(crate) struct PolicyDef {
    pub name: &'static str,
    pub source: &'static str,
    pub reacts: Box<dyn Fn(&dyn Any) -> bool>,
    pub run: PolicyRun,
}

pub(crate) type SagaStart = Rc<dyn Fn(Effects, String, Box<dyn Any>) -> LocalFut>;

pub(crate) struct SagaDef {
    pub name: &'static str,
    pub start: SagaStart,
}

pub(crate) type WorldRule = Rc<dyn Fn(&World<'_>) -> bool>;

pub(crate) struct ModelDef {
    pub name: String,
    pub aggregates: Vec<Rc<AggregateDef>>,
    pub views: Vec<Rc<ViewDef>>,
    pub policies: Vec<Rc<PolicyDef>>,
    pub sagas: Vec<Rc<SagaDef>>,
    pub invariants: Vec<(String, WorldRule)>,
    pub eventually: Vec<(String, WorldRule)>,
    pub sometimes: Vec<(String, WorldRule)>,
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
                invariants: Vec::new(),
                eventually: Vec::new(),
                sometimes: Vec::new(),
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

fn initial<S: Default + 'static>() -> Box<dyn Any> {
    Box::new(S::default())
}
fn clone_state<S: Clone + 'static>(state: &dyn Any) -> Box<dyn Any> {
    Box::new(
        state
            .downcast_ref::<S>()
            .expect("a state of its aggregate")
            .clone(),
    )
}
fn state_json<S: serde::Serialize + 'static>(state: &dyn Any) -> Value {
    to_json(
        state
            .downcast_ref::<S>()
            .expect("a state of its declaration"),
    )
}
fn apply<A: Aggregate>(state: &mut Box<dyn Any>, event: &dyn Any) {
    let state = state
        .downcast_mut::<A::State>()
        .expect("a state of its aggregate");
    let event = event
        .downcast_ref::<A::Event>()
        .unwrap_or_else(|| panic!("an event that is not {}'s was recorded on it", A::NAME));
    *state = A::evolve(std::mem::take(state), event);
}
fn view_keys<V: Folds<A>, A: Aggregate>(id: &str, event: &dyn Any) -> Vec<String> {
    V::keys(
        &Ref::new(id),
        event
            .downcast_ref::<A::Event>()
            .expect("an event of the view's source"),
    )
}
fn view_fold<V: Folds<A>, A: Aggregate>(state: &mut Box<dyn Any>, id: &str, event: &dyn Any) {
    let state = state
        .downcast_mut::<V::State>()
        .expect("a state of its view");
    let event = event
        .downcast_ref::<A::Event>()
        .expect("an event of the view's source");
    *state = V::fold(std::mem::take(state), &Ref::new(id), event);
}

impl ModelBuilder {
    /// An aggregate of the model.
    ///
    /// # Panics
    /// Never when it is declared; a story panics later if an event or a state of another type reaches it.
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
        let invariants = A::invariants();
        let transitions = A::transitions();
        for (i, rule) in invariants.iter().enumerate() {
            if invariants[..i].iter().any(|other| other.name == rule.name) {
                self.problems.push(format!(
                    "{} has two invariants named {}",
                    A::NAME,
                    rule.name
                ));
            }
        }
        for (i, rule) in transitions.iter().enumerate() {
            if transitions[..i].iter().any(|other| other.name == rule.name)
                || invariants.iter().any(|other| other.name == rule.name)
            {
                self.problems
                    .push(format!("{} has two rules named {}", A::NAME, rule.name));
            }
        }
        self.def.aggregates.push(Rc::new(AggregateDef {
            name: A::NAME,
            initial: initial::<A::State>,
            clone_state: clone_state::<A::State>,
            state_json: state_json::<A::State>,
            apply: apply::<A>,
            invariants: invariants
                .into_iter()
                .map(|rule| {
                    let holds = rule.holds;
                    let check: Box<dyn Fn(&dyn Any) -> bool> = Box::new(move |state| {
                        holds(
                            state
                                .downcast_ref::<A::State>()
                                .expect("a state of its aggregate"),
                        )
                    });
                    (rule.name, check)
                })
                .collect(),
            transitions: transitions
                .into_iter()
                .map(|rule| {
                    let holds = rule.holds;
                    let check: Box<dyn Fn(&dyn Any, &dyn Any) -> bool> =
                        Box::new(move |before, after| {
                            holds(
                                before
                                    .downcast_ref::<A::State>()
                                    .expect("a state of its aggregate"),
                                after
                                    .downcast_ref::<A::State>()
                                    .expect("a state of its aggregate"),
                            )
                        });
                    (rule.name, check)
                })
                .collect(),
        }));
        self
    }

    /// A view, folding one aggregate's events. Call it once per aggregate the view folds.
    ///
    /// # Panics
    /// Never when it is declared; a story panics later if an event or a state of another type reaches it.
    pub fn view<V: Folds<A>, A: Aggregate>(mut self) -> Self {
        let source = ViewSource {
            keys: view_keys::<V, A>,
            fold: view_fold::<V, A>,
        };
        if let Some(at) = self.def.views.iter().position(|v| v.name == V::NAME) {
            let view = Rc::get_mut(&mut self.def.views[at]).expect("a model being built");
            if view.sources.insert(A::NAME, source).is_some() {
                self.problems
                    .push(format!("the view {} folds {} twice", V::NAME, A::NAME));
            }
        } else {
            self.def.views.push(Rc::new(ViewDef {
                name: V::NAME,
                initial: initial::<V::State>,
                state_json: state_json::<V::State>,
                sources: HashMap::from([(A::NAME, source)]),
            }));
        }
        self
    }

    /// A policy, with whatever it holds (its ports and adapters).
    ///
    /// # Panics
    /// Never when it is declared; a story panics later if an event or a state of another type reaches it.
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
            reacts: Box::new(|event| {
                event
                    .downcast_ref::<<P::Source as Aggregate>::Event>()
                    .is_some_and(P::reacts_to)
            }),
            run: Rc::new(move |cx, id, event, seq, at| {
                let policy = policy.clone();
                let event = event
                    .downcast_ref::<<P::Source as Aggregate>::Event>()
                    .expect("an event of the policy's source")
                    .clone();
                Box::pin(async move {
                    policy
                        .react(
                            cx,
                            Trigger {
                                source: Ref::new(id),
                                event,
                                seq,
                                at,
                            },
                        )
                        .await;
                })
            }),
        }));
        self
    }

    /// A saga, with whatever it holds.
    ///
    /// # Panics
    /// Never when it is declared; a story panics later if an event or a state of another type reaches it.
    pub fn saga<S: Saga>(mut self, saga: S) -> Self {
        if self.def.sagas.iter().any(|s| s.name == S::NAME) {
            self.problems
                .push(format!("two sagas are named {}", S::NAME));
            return self;
        }
        let saga = Rc::new(saga);
        self.def.sagas.push(Rc::new(SagaDef {
            name: S::NAME,
            start: Rc::new(move |cx, key, input| {
                let saga = saga.clone();
                let input = *input.downcast::<S::Input>().expect("an input of the saga");
                Box::pin(async move {
                    let rt = cx.runtime();
                    let ended = match saga.run(cx, key.clone(), input).await {
                        Ok(result) => RunStatus::Completed(to_json(&result)),
                        Err(rejection) => RunStatus::Rejected(to_json(&rejection)),
                    };
                    rt.borrow_mut()
                        .sagas
                        .insert((S::NAME.to_string(), key), ended);
                })
            }),
        }));
        self
    }

    fn rule(
        mut self,
        kind: usize,
        name: &str,
        holds: impl Fn(&World<'_>) -> bool + 'static,
    ) -> Self {
        let all = [
            &self.def.invariants,
            &self.def.eventually,
            &self.def.sometimes,
        ];
        if all
            .iter()
            .any(|rules| rules.iter().any(|(other, _)| other == name))
        {
            self.problems
                .push(format!("two of the model's rules are named {name}"));
        }
        let entry = (name.to_string(), Rc::new(holds) as WorldRule);
        match kind {
            0 => self.def.invariants.push(entry),
            1 => self.def.eventually.push(entry),
            _ => self.def.sometimes.push(entry),
        }
        self
    }

    /// A rule that holds whenever nothing is left to react.
    pub fn invariant(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.rule(0, name, holds)
    }

    /// A rule that holds once every reaction and scheduled command has run.
    pub fn eventually(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.rule(1, name, holds)
    }

    /// What some sequence of commands must reach: a model that refuses everything fails it.
    pub fn sometimes(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.rule(2, name, holds)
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

impl World<'_> {
    /// Every instance of an aggregate that recorded something, in the order each first did.
    #[must_use]
    pub fn instances<A: Aggregate>(&self) -> Vec<(Ref<A>, A::State)> {
        self.inner
            .streams
            .iter()
            .filter(|stream| stream.aggregate == A::NAME)
            .filter_map(|stream| {
                Some((
                    Ref::new(stream.id.clone()),
                    stream.state.downcast_ref::<A::State>()?.clone(),
                ))
            })
            .collect()
    }

    /// One instance's state: the initial state when it recorded nothing.
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        self.inner.state_of::<A>(instance.id())
    }

    /// One key of a view, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, key: &str) -> Option<V::State> {
        self.inner
            .views
            .get(&(V::NAME, key.to_string()))
            .and_then(|state| state.downcast_ref::<V::State>())
            .cloned()
    }

    /// Every key of a view, in key order.
    #[must_use]
    pub fn views<V: View>(&self) -> Vec<(String, V::State)> {
        self.inner
            .views
            .iter()
            .filter(|((name, _), _)| *name == V::NAME)
            .filter_map(|((_, key), state)| {
                Some((key.clone(), state.downcast_ref::<V::State>()?.clone()))
            })
            .collect()
    }

    /// Where a saga run is.
    pub fn saga<S: Saga>(&self, key: &str) -> crate::domain::SagaStatus<S::Output, S::Rejection> {
        use crate::domain::SagaStatus;
        match self
            .inner
            .sagas
            .get(&(S::NAME.to_string(), key.to_string()))
        {
            None => SagaStatus::NotStarted,
            Some(RunStatus::Running) => SagaStatus::Running,
            Some(RunStatus::Completed(json)) => {
                serde_json::from_value(json.clone()).map_or(SagaStatus::Died, SagaStatus::Completed)
            }
            Some(RunStatus::Rejected(json)) => {
                serde_json::from_value(json.clone()).map_or(SagaStatus::Died, SagaStatus::Rejected)
            }
            Some(RunStatus::Died(_)) => SagaStatus::Died,
        }
    }

    /// The time on the model's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        Timestamp(self.inner.now)
    }
}
