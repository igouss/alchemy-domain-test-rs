use super::{CommandList, Step, Taken, Transition, command_specs};
use crate::Block;
use crate::Message;
use crate::block::{Name, StreamRef};
use crate::dynamic::{AggregateSpec, Fault, Key, StepVal, Val};
use crate::message::typed;
use crate::model::{ModelDef, Written};
use crate::runtime::Inner;
use crate::view::Source;
use crate::{Envelope, Invariant};
use std::any::TypeId;
use std::borrow::Borrow;
use std::fmt;
use std::marker::PhantomData;

/// A thing whose rules must hold in one transaction. It decides commands
/// against its state, and its state is the fold of the events it recorded.
/// Its streams are named after it, as its [`Block`] names it (`Account/a-1`):
/// [`#[derive(Block)]`](macro@Block). [The crate's example](crate#examples)
/// declares one.
///
/// `State::default()` is the state of an instance that recorded nothing.
pub trait Aggregate: Block + Sized + 'static {
    /// The state commands are decided against.
    type State: Message + Default;
    /// What it records when it accepts a command, and folds into its state.
    type Event: Message;
    /// The commands it decides, each one it implements [`Handles`](crate::Handles) for:
    /// `(OpenAccount, DepositMoney, WithdrawMoney)`, one command alone, or
    /// `()` for an aggregate that only folds what decisions record on it.
    /// The model sends each to it.
    type Commands: CommandList<Self>;

    /// Apply an event to the state. Total: it never refuses, because
    /// `decide` already did. The envelope says where and when the event was
    /// committed (its `at` is the commit time, for state kept per day, say).
    fn evolve(state: Self::State, event: &Self::Event, envelope: &Envelope<'_>) -> Self::State;

    /// What no state may be. `Verify` looks for a sequence that breaks one;
    /// a story or a host told to enforce them (`enforce_invariants`) refuses
    /// every command whose events would break one.
    #[must_use]
    fn invariants() -> Vec<Invariant<Self::State>> {
        Vec::new()
    }

    /// What no command may do: each rule reads the [`Step`] a command took.
    /// `Verify` holds every step that records an event to them; a story
    /// never calls them.
    #[must_use]
    fn transitions() -> Vec<Transition<Self>> {
        Vec::new()
    }

    /// The instance with this id.
    #[must_use]
    fn at(id: impl Into<String>) -> Ref<Self> {
        Ref::new(id)
    }
}

/// One instance of an aggregate, or one key of a view's emitted events:
/// `Account::at("a-1")`, which a view's `keys` is given in [the view module's
/// example](crate::view#examples).
pub struct Ref<A> {
    id: String,
    aggregate: PhantomData<fn() -> A>,
}

impl<A: Source> Ref<A> {
    /// The instance with id `id` (for a view, the key `id`): its stream is `Aggregate/id`.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Ref { id: id.into(), aggregate: PhantomData }
    }
    /// Its id within its aggregate: `a-1` of `Account/a-1`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The instance's stream: `Aggregate/id` (`View/key` for a view's emitted events).
    #[must_use]
    pub fn stream(&self) -> StreamRef {
        StreamRef::new(A::origin(), &self.id)
    }
}

impl<A> Clone for Ref<A> {
    fn clone(&self) -> Self {
        Ref { id: self.id.clone(), aggregate: PhantomData }
    }
}
impl<A: Source> fmt::Debug for Ref<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.stream(), f)
    }
}
impl<A: Source> fmt::Display for Ref<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.stream(), f)
    }
}
impl<A> PartialEq for Ref<A> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<A> Eq for Ref<A> {}
impl<A> PartialOrd for Ref<A> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<A> Ord for Ref<A> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
impl<A> std::hash::Hash for Ref<A> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
impl<A> AsRef<str> for Ref<A> {
    fn as_ref(&self) -> &str {
        &self.id
    }
}
impl<A> Borrow<str> for Ref<A> {
    fn borrow(&self) -> &str {
        &self.id
    }
}
impl<A> From<Ref<A>> for String {
    fn from(instance: Ref<A>) -> String {
        instance.id
    }
}

pub(crate) fn aggregate_spec<A: Aggregate>() -> AggregateSpec {
    let mut spec = AggregateSpec::new(
        Name::of_static(A::NAME),
        Val::new(A::State::default()),
        |state: &mut Val, event: &Val, envelope: &Envelope<'_>| {
            let event = typed::<A::Event>(event, "an event")?;
            let state = state.make_mut::<A::State>().ok_or_else(|| {
                Fault::new(format!("an instance of {} holds another state", A::NAME))
            })?;
            *state = A::evolve(std::mem::take(state), event, envelope);
            Ok(())
        },
    );
    for rule in A::invariants() {
        let holds = rule.holds;
        let written = Written::new(rule.source, move |state: &Val| {
            Ok(holds(typed::<A::State>(state, "a state")?))
        });
        spec = spec.invariant(Name::of_static(rule.name), written);
    }
    for rule in A::transitions() {
        let holds = rule.holds;
        let written = Written::new(rule.source, move |step: &StepVal<'_, Val>| {
            let events = (step.events.iter())
                .map(|event| typed::<A::Event>(event, "an event").cloned())
                .collect::<Result<Vec<_>, _>>()?;
            let taken =
                Taken { command: step.command.as_any(), events: &events, services: step.services };
            Ok(holds(&Step::new(
                typed::<A::State>(step.before, "a state")?,
                typed::<A::State>(step.after, "a state")?,
                &taken,
            )))
        });
        spec = spec.transition(Name::of_static(rule.name), written);
    }
    AggregateSpec { ty: Some(TypeId::of::<A>()), commands: command_specs::<A>(), ..spec }
}

/// One instance's state, as `A`'s: the initial state when it recorded
/// nothing, or when the model's aggregate of `A`'s name is not `A`.
pub(crate) fn state_of<A: Aggregate>(
    model: &ModelDef,
    inner: &Inner,
    instance: &Ref<A>,
) -> A::State {
    model
        .aggregate_of(&Key::of::<A>())
        .ok()
        .and_then(|aggregate| {
            inner
                .instance(aggregate, instance.id())
                .and_then(|found| found.state.downcast_ref::<A::State>().cloned())
        })
        .unwrap_or_default()
}
