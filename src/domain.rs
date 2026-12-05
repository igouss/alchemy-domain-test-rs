//! The building blocks of a model: aggregates, commands, views, policies,
//! sagas and the operations of external systems.

use crate::runtime::Effects;
use crate::time::Timestamp;
use crate::value::Message;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

/// A thing whose rules must hold in one transaction. It decides commands
/// against its state, and its state is the fold of the events it recorded.
///
/// `State::default()` is the state of an instance that recorded nothing.
pub trait Aggregate: Sized + 'static {
    /// The aggregate's name: its streams are `NAME/id`.
    const NAME: &'static str;
    type State: Message + Default;
    type Event: Message;

    /// Apply an event to the state. Total: it never refuses, because
    /// `decide` already did.
    fn evolve(state: Self::State, event: &Self::Event) -> Self::State;

    /// What no state may be. `Verify` looks for a sequence that breaks one.
    #[must_use]
    fn invariants() -> Vec<Invariant<Self::State>> {
        Vec::new()
    }

    /// What no command may do to the state.
    #[must_use]
    fn transitions() -> Vec<Transition<Self::State>> {
        Vec::new()
    }

    /// The instance with this id.
    fn at(id: impl Into<String>) -> Ref<Self> {
        Ref::new(id)
    }
}

/// A rule every state of an aggregate keeps.
pub struct Invariant<S> {
    pub name: &'static str,
    pub holds: fn(&S) -> bool,
}

impl<S> Invariant<S> {
    pub fn new(name: &'static str, holds: fn(&S) -> bool) -> Self {
        Invariant { name, holds }
    }
}

/// A rule every command keeps, from the state before it to the state after.
pub struct Transition<S> {
    pub name: &'static str,
    pub holds: fn(&S, &S) -> bool,
}

impl<S> Transition<S> {
    pub fn new(name: &'static str, holds: fn(&S, &S) -> bool) -> Self {
        Transition { name, holds }
    }
}

/// One instance of an aggregate.
pub struct Ref<A> {
    id: String,
    aggregate: PhantomData<fn() -> A>,
}

impl<A: Aggregate> Ref<A> {
    pub fn new(id: impl Into<String>) -> Self {
        Ref {
            id: id.into(),
            aggregate: PhantomData,
        }
    }
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The instance's stream: `Aggregate/id`.
    #[must_use]
    pub fn stream(&self) -> String {
        format!("{}/{}", A::NAME, self.id)
    }
}

impl<A> Clone for Ref<A> {
    fn clone(&self) -> Self {
        Ref {
            id: self.id.clone(),
            aggregate: PhantomData,
        }
    }
}
impl<A: Aggregate> fmt::Debug for Ref<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", A::NAME, self.id)
    }
}
impl<A> PartialEq for Ref<A> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// A request to change something. Its aggregate decides it: the events it
/// records, or the rejection it is refused with.
pub trait Command: Message {
    type Aggregate: Handles<Self>;
    /// Every way the command is refused: an enum, or [`Never`](crate::Never).
    type Rejection: Message;
    /// What the sender gets back: `()` for nothing.
    type Reply: Message;

    /// The id of the instance the command is for.
    fn target(&self) -> String;
}

/// An aggregate's decision of one command.
pub trait Handles<C: Command>: Aggregate {
    /// The events to record, or a rejection. Pure: it reads the state, the
    /// command, the clock and what the command's middleware provided.
    ///
    /// # Errors
    /// The rejection the command is refused with.
    fn decide(
        state: &Self::State,
        command: &C,
        cx: &Cx<'_>,
    ) -> Result<Vec<Self::Event>, C::Rejection>;

    /// The reply, from the state after the events.
    fn reply(state: &Self::State, command: &C) -> C::Reply;
}

/// What an accepted command returns.
#[derive(Clone, Debug)]
pub struct Receipt<R> {
    pub reply: R,
    /// The stream the command was recorded on: `Aggregate/id`.
    pub stream: String,
    /// How many events the stream holds now.
    pub version: u64,
}

/// What a `decide` sees besides the state and the command.
pub struct Cx<'a> {
    pub(crate) now: Timestamp,
    pub(crate) services: &'a Services,
}

impl Cx<'_> {
    /// The time the command is stamped with.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.now
    }
    /// A service the command's middleware (or a story's `provide`) provided.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.services.get::<T>()
    }
    /// Like [`get`](Self::get), for a service the command cannot be decided without.
    #[must_use]
    ///
    /// # Panics
    /// When the service was not provided.
    pub fn require<T: 'static>(&self) -> &T {
        self.services.get::<T>().unwrap_or_else(|| {
            panic!(
                "{} is not provided: provide it before the command is sent",
                crate::value::short_type_name::<T>()
            )
        })
    }
}

/// The services provided to commands, by type.
#[derive(Clone, Default)]
pub struct Services(Rc<HashMap<TypeId, Rc<dyn Any>>>);

impl Services {
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref::<T>())
    }
    /// These services, with one more (replacing an earlier one of its type).
    #[must_use]
    pub fn with<T: 'static>(mut self, value: T) -> Self {
        self.insert(TypeId::of::<T>(), Rc::new(value));
        self
    }
    pub(crate) fn insert(&mut self, id: TypeId, value: Rc<dyn Any>) {
        Rc::make_mut(&mut self.0).insert(id, value);
    }
    pub(crate) fn remove(&mut self, id: TypeId) {
        Rc::make_mut(&mut self.0).remove(&id);
    }
}

/// A question someone asks, answered from the events: a read model keyed by
/// what it is about. It folds each aggregate it implements [`Folds`] for.
pub trait View: 'static {
    const NAME: &'static str;
    type State: Message + Default;
}

/// How a view folds one aggregate's events.
pub trait Folds<A: Aggregate>: View {
    /// The view keys an event goes to: the source's id, unless said otherwise.
    fn keys(source: &Ref<A>, _event: &A::Event) -> Vec<String> {
        vec![source.id().to_string()]
    }
    fn fold(state: Self::State, source: &Ref<A>, event: &A::Event) -> Self::State;
}

/// What a policy is given for each event it reacts to.
#[derive(Clone, Debug)]
pub struct Trigger<A: Aggregate> {
    /// The instance the event was recorded on.
    pub source: Ref<A>,
    pub event: A::Event,
    /// The event's number on its stream, from 1.
    pub seq: u64,
    /// When it was recorded.
    pub at: Timestamp,
}

/// "Whenever this happens, do that." It runs after the event commits, in
/// order per source instance, and acts by sending commands, calling external
/// systems and starting sagas. It handles every failure itself.
pub trait Policy: 'static {
    const NAME: &'static str;
    type Source: Aggregate;

    /// The events it reacts to: every one, unless said otherwise.
    fn reacts_to(_event: &<Self::Source as Aggregate>::Event) -> bool {
        true
    }

    fn react(&self, cx: Effects, trigger: Trigger<Self::Source>) -> impl Future<Output = ()>;
}

/// A process with steps and waits, keyed by what it is about. Starting it
/// again with the same key is the same run.
pub trait Saga: 'static {
    const NAME: &'static str;
    type Input: Message;
    type Output: Message;
    /// Every way a run is refused: an enum, or [`Never`](crate::Never).
    type Rejection: Message;

    fn run(
        &self,
        cx: Effects,
        key: String,
        input: Self::Input,
    ) -> impl Future<Output = Result<Self::Output, Self::Rejection>>;
}

/// Something a saga run waits for, completed from outside with a value.
pub trait Signal: 'static {
    const NAME: &'static str;
    type Value: Message;
}

/// Where a saga run is.
#[derive(Clone, Debug, PartialEq)]
pub enum SagaStatus<O, R> {
    NotStarted,
    Running,
    Completed(O),
    Rejected(R),
    /// The run died with a defect. As an expectation it matches any defect.
    Died,
}

/// One operation of an external system: the value is its arguments.
pub trait Operation: Message {
    /// The system: `FraudCheck`.
    const SYSTEM: &'static str;
    /// The operation: `score`.
    const NAME: &'static str;
    type Output: Message;
    /// The error the system refuses with: an enum, or [`Never`](crate::Never).
    type Error: Message;
}
