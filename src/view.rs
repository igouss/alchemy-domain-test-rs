//! Views: read models keyed by what they are about. A view folds the events
//! of aggregates and of other views, and can emit events of its own, which
//! other views fold and policies react to.

use crate::aggregate::{Aggregate, Envelope, Ref};
use crate::block::Block;
use crate::block::list::{List, Takes};
use crate::block::{Name, Origin};
use crate::context::Context;
use crate::dynamic::{DeliveryVal, Fault, FoldVal, Val, ViewSourceSpec, ViewSpec};
use crate::message::{Message, typed};
use crate::read::{Validated, Validates, ViewRegistration, view_guard};
use crate::resources::Resources;
use crate::runtime::EmissionVal;
use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

/// Declares a [`View`](trait@View) as `#[view(..)]` says: its `sources`;
/// its `state`, the events it emits (`event`), and the `context` and
/// `rejection` that guard its reads, `()`, [`Infallible`](std::convert::Infallible),
/// `()` and `Infallible` unless it says; and its `name`, the type's unless it
/// says, as its [`Block`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::Account;
/// /// How many times each account's balance moved.
/// #[derive(Debug, View)]
/// #[view(state = u32, sources(Account))]
/// struct Movements;
///
/// impl Folds<Account> for Movements {
///     fn fold(moved: u32, fold: &Fold<'_, Account>) -> u32 {
///         moved + u32::from(fold.event.balance_after().is_some())
///     }
/// }
///
/// Model::builder("Bank").aggregate(Account).view(Movements);
/// ```
///
/// Its sources are a list, each a type:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::Account;
/// #[derive(Debug, View)]
/// #[view(state = u32, sources = Account)]
/// struct Movements;
/// ```
///
/// A guard it does not have is left out, not written as the default, which
/// would read as a guard (`context = ()` or `rejection = Infallible` is refused):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::Account;
/// #[derive(Debug, View)]
/// #[view(sources(Account), context = ())]
/// struct Movements;
///
/// impl Folds<Account> for Movements {}
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::View;

/// A question someone asks, answered from the events: a read model keyed by
/// what it is about.
///
/// It lists its sources in [`Sources`](Self::Sources) and implements
/// [`Folds`] for each: aggregates, or other views' emitted events
/// ([`Emitted`]), as upstream's view `from` lists them. A model registers
/// it once, with [`ModelBuilder::view`](crate::model::ModelBuilder::view): as
/// it is when anyone reads it or it judges its own reads, or with its
/// validator ([`validated_by`](Self::validated_by)).
///
/// A view that only emits (a stateless view) has `State = ()`; a view that
/// emits nothing has `Event = Infallible`.
///
/// [`#[derive(View)]`](macro@View) declares it from what differs from the
/// defaults; an impl by hand says every item, and its name in an `impl Block`.
/// One that declares no request context and no rejection is one anyone
/// reads, registered as it is:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use std::convert::Infallible;
/// # use bank_domain::Account;
/// /// How many events each account recorded.
/// #[derive(Debug)]
/// struct Movements;
///
/// impl Block for Movements {
///     const NAME: &'static str = "Movements";
/// }
///
/// impl View for Movements {
///     type State = u32;
///     type Event = Infallible;
///     type Context = ();
///     type Rejection = Infallible;
///     type Sources = (Account,);
/// }
///
/// impl Folds<Account> for Movements {
///     fn fold(moved: u32, _: &Fold<'_, Account>) -> u32 {
///         moved + 1
///     }
/// }
///
/// Model::builder("Bank").aggregate(Account).view(Movements).build().unwrap();
/// ```
pub trait View: Block + Sized + 'static + sealed::FoldsItsSources {
    /// What one key holds, folded from its sources' events: `default()` before the first.
    type State: Message + Default;
    /// The events it emits, as [`Folds::emit`] decides: [`Infallible`](std::convert::Infallible)
    /// for none. The type is the declaration: a typed view emits nothing else.
    type Event: Message;
    /// The request contexts a client's read of it is sent with, which its
    /// validator reads (upstream's `middleware`): `()` for none.
    type Context: Context;
    /// What its validator refuses a client's read with (upstream's
    /// `rejects`): [`Infallible`](std::convert::Infallible) for none. A view that
    /// declares a context or a rejection guards its reads: a model takes it
    /// judging its own reads, or with its validator
    /// ([`validated_by`](Self::validated_by)).
    type Rejection: Message;

    /// The sources it folds, each one it implements [`Folds`] for, as a
    /// tuple of up to twelve: `(Account,)`, `(Account, Emitted<Orders>)`.
    type Sources;

    /// It, with the validator that judges each client's read of it, which
    /// each run of the model builds afresh with `make` over its
    /// [`Resources`] (upstream's `V.toLayer(validate)`), for a model to
    /// register: `.view(V.validated_by(make))`.
    /// A view that judges its own reads is registered as it is.
    fn validated_by<H: Validates<Self>>(
        self,
        make: impl Fn(&mut Resources) -> H + 'static,
    ) -> impl ViewRegistration {
        Validated::<Self, Val>::new(view_guard(move |resources| Rc::new(make(resources))))
    }
}

/// What the runtime reads of a [`Source`] and of a view's `Sources`, and why
/// no other crate can implement them (the sealed-trait pattern: the trait is
/// public, the module that holds it is not).
pub(crate) mod sealed {
    use crate::block::Origin;
    use crate::dynamic::ViewSourceSpec;
    use std::any::TypeId;

    /// Each of a view's `Sources`, lowered with how the view folds it.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` does not fold each of its `Sources`",
        label = "each of its `Sources` is a source it `Folds`",
        note = "a view's `Sources` is a tuple of the sources it implements `Folds` for: `(Account,)`, `(Account, Emitted<Orders>)`, up to twelve, or `()`"
    )]
    pub trait FoldsItsSources {
        /// Its sources, in order, each with how it folds it.
        fn sources() -> Vec<ViewSourceSpec>;
    }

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
    /// The events it carries: the aggregate's recorded ones, or the view's emitted ones.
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
/// `impl Folds<Emitted<Orders>> for Revenue`, listed in its `Sources`,
/// `#[view(sources(Emitted<Orders>))]`.
#[derive(Debug)]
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
    /// The key the event goes to, which its consumer keeps state or order by.
    pub key: String,
    /// The named route it goes through, which the consumer is told; `None` for none.
    pub route: Option<Name>,
}

impl To {
    /// A key, through no named route.
    pub fn key(key: impl Into<String>) -> To {
        To { key: key.into(), route: None }
    }
    /// A key, through the route named `route`.
    pub fn route(route: impl Into<Name>, key: impl Into<String>) -> To {
        To { key: key.into(), route: Some(route.into()) }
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

/// One event of a source, as a view folds it into one key or a projection
/// handles it (upstream's `Projection.Input`).
#[derive(Debug)]
pub struct Fold<'a, S: Source> {
    /// The key it was routed to.
    pub key: &'a str,
    /// The route named in `keys` that brought it here, if any.
    pub route: Option<&'a str>,
    /// The aggregate instance (or the view key) the event came from.
    pub source: &'a Ref<S>,
    /// The event, as its source recorded or emitted it.
    pub event: &'a S::Event,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: &'a S::State,
    /// Where the event was recorded: the source's stream (`View/key` for a
    /// view's event), its number there, the commit time and the command id.
    pub envelope: Envelope<'a>,
    /// Its place in its key's log, from 1: among the events a view key folded,
    /// or the inputs a projection key was given. Routes to one key share it.
    pub position: u64,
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
    /// The event the key emitted.
    pub event: V::Event,
    /// The key's state after the fold that emitted it.
    pub state: V::State,
}

impl<V: View> Clone for Emission<V> {
    fn clone(&self) -> Self {
        Emission { event: self.event.clone(), state: self.state.clone() }
    }
}
impl<V: View> fmt::Debug for Emission<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Emission").field("event", &self.event).field("state", &self.state).finish()
    }
}
impl<V: View> PartialEq for Emission<V> {
    fn eq(&self, other: &Self) -> bool {
        self.event == other.event && self.state == other.state
    }
}

/// A delivered event of `S` and the source's state after it, as `S`'s types.
pub(crate) fn parts<'v, S: Source>(
    event: &'v Val,
    state: &'v Val,
) -> Result<(&'v S::Event, &'v S::State), Fault> {
    Ok((typed(event, "an event")?, typed(state, "a source's state")?))
}

/// The fold of `S` the runtime's `folding` is, of the event from `source`.
fn fold_of<'a, S: Source>(folding: &FoldVal<'a>, source: &'a Ref<S>) -> Result<Fold<'a, S>, Fault> {
    let (event, state) = parts::<S>(folding.event, folding.state)?;
    Ok(Fold {
        key: folding.key,
        route: folding.route,
        source,
        event,
        state,
        envelope: folding.envelope,
        position: folding.position,
    })
}

/// How a view `V` folds its source `S`, lowered into the source's spec.
fn view_source<V: Folds<S>, S: Source>() -> ViewSourceSpec {
    let spec = ViewSourceSpec::new(S::origin())
        .keys(|delivered: &DeliveryVal<'_>| {
            let (event, state) = parts::<S>(delivered.event, delivered.state)?;
            Ok(V::keys(&Ref::new(delivered.source.key()), event, state))
        })
        .fold(|state: &mut Val, folding: &FoldVal<'_>| {
            let source = Ref::new(folding.source.key());
            let fold = fold_of::<S>(folding, &source)?;
            let state = state
                .make_mut::<V::State>()
                .ok_or_else(|| Fault::new(format!("a key of {} holds another state", V::NAME)))?;
            *state = V::fold(std::mem::take(state), &fold);
            Ok(())
        })
        .emit(|folding: &FoldVal<'_>, before: &Val, after: &Val| {
            let source = Ref::new(folding.source.key());
            let fold = fold_of::<S>(folding, &source)?;
            let before = typed::<V::State>(before, "a view's state")?;
            let after = typed::<V::State>(after, "a view's state")?;
            Ok(V::emit(&fold, before, after).into_iter().map(Val::new).collect())
        });
    ViewSourceSpec { ty: Some(S::block_type()), ..spec }
}

/// The sources a view `V` folds, as its [`View::Sources`] lists them.
pub(crate) struct ViewSources<V>(Vec<ViewSourceSpec>, PhantomData<fn() -> V>);

impl<V: Folds<S>, S: Source> Takes<S> for ViewSources<V> {
    fn take(&mut self) {
        self.0.push(view_source::<V, S>());
    }
}

impl<V: View> sealed::FoldsItsSources for V
where
    V::Sources: List<ViewSources<V>>,
{
    fn sources() -> Vec<ViewSourceSpec> {
        let mut sources = ViewSources(Vec::new(), PhantomData);
        V::Sources::list(&mut sources);
        sources.0
    }
}

/// A view, lowered. A source listed twice is the model's problem, as
/// hosting finds it in any view.
pub(crate) fn view_spec<V: View>() -> ViewSpec {
    ViewSpec {
        ty: Some(TypeId::of::<V>()),
        sources: V::sources(),
        ..ViewSpec::new(Name::of_static(V::NAME)).initial(Val::new(V::State::default()))
    }
}

/// One emission of a key of `V`, as `V`'s types: none when it is not
/// (only the model's view of `V`'s name emits under it, of its types).
pub(crate) fn emission<V: View>(emitted: &EmissionVal) -> Option<Emission<V>> {
    Some(Emission {
        event: emitted.event.downcast_ref::<V::Event>()?.clone(),
        state: emitted.state.downcast_ref::<V::State>()?.clone(),
    })
}
