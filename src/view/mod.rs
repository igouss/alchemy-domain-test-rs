//! Views: read models keyed by what they are about. A view folds the events
//! of aggregates and of other views, and can emit events of its own, which
//! other views fold and policies react to.

pub(crate) mod lower;

use crate::aggregate::{Aggregate, Ref};
use crate::dynamic::{Name, Origin};
use crate::message::Message;
use crate::model::ViewSources;
use crate::time::Timestamp;
use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;

/// A question someone asks, answered from the events: a read model keyed by
/// what it is about.
///
/// It lists its sources in [`sources`](Self::sources) and implements
/// [`Folds`] for each: aggregates, or other views' emitted events
/// ([`Emitted`]), as upstream's view `from` lists them. A model registers
/// it once, with [`ModelBuilder::view`](crate::model::ModelBuilder::view).
///
/// A view that only emits (a stateless view) has `State = ()`; a view that
/// emits nothing has `Event = Never`.
pub trait View: Sized + 'static {
    const NAME: &'static str;
    type State: Message + Default;
    /// The events it emits, as [`Folds::emit`] decides: [`Never`](crate::message::Never)
    /// for none. The type is the declaration: a typed view emits nothing else.
    type Event: Message;

    /// The sources it folds, each one it implements [`Folds`] for:
    /// `sources.from::<Account>()`. Read once, as the model is declared:
    /// what a view folds is a fact of its type.
    fn sources(sources: &mut ViewSources<Self>);
}

/// What the runtime reads of a [`Source`], and why no other crate can
/// implement one (the sealed-trait pattern: the trait is public, the module
/// that holds it is not).
pub(crate) mod sealed {
    use crate::dynamic::Origin;
    use std::any::TypeId;

    pub trait Sealed {
        /// Where the events come from: the aggregate, or the view that emits them.
        fn origin() -> Origin;
        /// The type of the block the events come from: the aggregate, or the
        /// view that emits them. The model's block of the source's name must be of it.
        fn block_type() -> TypeId;
    }
}

/// What views fold and policies react to: an [`Aggregate`]'s events, or a
/// view's emitted events ([`Emitted`]). Each event comes with the state of
/// its source after it: a view's state, or `()` for an aggregate.
///
/// It is sealed: every aggregate is a source, and so is [`Emitted<V>`](Emitted)
/// for every view `V`; nothing else is.
pub trait Source: sealed::Sealed + 'static {
    type Event: Message;
    /// The state the source carries with each event.
    type State: Message;
}

impl<A: Aggregate> sealed::Sealed for A {
    fn origin() -> Origin {
        Origin::Aggregate(Name::of_static(A::NAME))
    }
    fn block_type() -> TypeId {
        TypeId::of::<A>()
    }
}
impl<A: Aggregate> Source for A {
    type Event = <A as Aggregate>::Event;
    type State = ();
}

/// The events a view emits, as a source of other views and of policies:
/// `impl Folds<Emitted<Orders>> for Revenue`, listed with
/// `sources.from::<Emitted<Orders>>()`.
pub struct Emitted<V>(PhantomData<fn() -> V>);

impl<V: View> Emitted<V> {
    /// The view key whose emitted events these are.
    pub fn at(key: impl Into<String>) -> Ref<Emitted<V>> {
        Ref::new(key)
    }
}

impl<V: View> sealed::Sealed for Emitted<V> {
    fn origin() -> Origin {
        Origin::View(Name::of_static(V::NAME))
    }
    fn block_type() -> TypeId {
        TypeId::of::<V>()
    }
}
impl<V: View> Source for Emitted<V> {
    type Event = V::Event;
    type State = V::State;
}

/// A view key an event goes to, through a named route or none.
///
/// A view that folds a source through several routes (a trade reaching both
/// its buyer's and its seller's key, say) gives each target its route: the
/// fold and the emission see which route they run for. Routes to the same key
/// run one after another, in the order given; keys run in the order they first appear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct To {
    pub key: String,
    pub route: Option<Name>,
}

impl To {
    /// A key, through no named route.
    pub fn key(key: impl Into<String>) -> To {
        To {
            key: key.into(),
            route: None,
        }
    }
    /// A key, through the route named `route`.
    pub fn route(route: impl Into<Name>, key: impl Into<String>) -> To {
        To {
            key: key.into(),
            route: Some(route.into()),
        }
    }
}

impl From<String> for To {
    fn from(key: String) -> To {
        To::key(key)
    }
}
impl From<&str> for To {
    fn from(key: &str) -> To {
        To::key(key)
    }
}

/// One event, as a view folds it into one key.
pub struct Fold<'a, S: Source> {
    /// The view key being folded.
    pub key: &'a str,
    /// The route it reached the key through, if named.
    pub route: Option<&'a str>,
    /// The instance (or the view key) the event came from.
    pub source: &'a Ref<S>,
    pub event: &'a S::Event,
    /// The source's state after the event: the upstream view's, or `()`.
    pub state: &'a S::State,
    /// The event's number on its stream (or its view key), from 1.
    pub seq: u64,
    /// When the event was recorded.
    pub at: Timestamp,
    /// The id of the command that recorded it (or that the view key
    /// emitting it folded).
    pub command_id: &'a str,
    /// The flow it belongs to: see [`Envelope::correlation_id`](crate::aggregate::Envelope::correlation_id).
    pub correlation_id: &'a str,
}

/// How a view folds one source's events, and what it emits for them.
pub trait Folds<S: Source>: View {
    /// The view keys (and routes) an event goes to, given the source's state
    /// after it (a view's, or `()` for an aggregate): the source's id, unless
    /// said otherwise.
    fn keys(source: &Ref<S>, _event: &S::Event, _state: &S::State) -> Vec<To> {
        vec![To::key(source.id())]
    }

    /// The key's state after the event: unchanged, unless said otherwise.
    fn fold(state: Self::State, _fold: &Fold<'_, S>) -> Self::State {
        state
    }

    /// The events the view emits for this one, given the key's state before
    /// and after the fold: none, unless said otherwise.
    fn emit(_fold: &Fold<'_, S>, _before: &Self::State, _after: &Self::State) -> Vec<Self::Event> {
        Vec::new()
    }
}

/// One event a view key emitted, with the key's state after the fold that emitted it.
pub struct Emission<V: View> {
    pub event: V::Event,
    pub state: V::State,
}

impl<V: View> Clone for Emission<V> {
    fn clone(&self) -> Self {
        Emission {
            event: self.event.clone(),
            state: self.state.clone(),
        }
    }
}
impl<V: View> fmt::Debug for Emission<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Emission")
            .field("event", &self.event)
            .field("state", &self.state)
            .finish()
    }
}
impl<V: View> PartialEq for Emission<V> {
    fn eq(&self, other: &Self) -> bool {
        self.event == other.event && self.state == other.state
    }
}
