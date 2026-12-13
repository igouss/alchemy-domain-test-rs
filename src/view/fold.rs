use super::To;
use super::sealed::{self, Source};
use crate::Block;
use crate::Envelope;
use crate::Message;
use crate::aggregate::Ref;
use crate::context::Context;
use crate::dynamic::Val;
use crate::read::sealed::ViewRegistration;
use crate::read::{Validated, Validates, view_guard};
use crate::resources::Resources;
use std::rc::Rc;

/// Declares a [`View`](trait@View) as `#[view(..)]` says: its `sources`;
/// its `state`, the events it emits (`event`), and the `context` and
/// `rejection` that guard its reads, `()`, [`Infallible`](std::convert::Infallible),
/// `()` and `Infallible` unless it says; and its `name`, the type's unless it
/// says, as its [`Block`].
///
/// # Examples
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
/// ([`Emitted`](super::Emitted)), as upstream's view `from` lists them. A model registers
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
/// reads, registered as it is.
///
/// # Examples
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
pub trait View: Block + Sized + 'static {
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
    type Sources: sealed::FoldedBy<Self>;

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

/// One event of a source, as a view folds it into one key or a projection
/// handles it (upstream's `Projection.Input`). See [the view module's
/// example](crate::view#examples).
#[derive(Debug)]
#[non_exhaustive]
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
    /// Where the event was recorded: its stream is `View/key` for a view's event.
    pub envelope: Envelope<'a>,
    /// Its place in its key's log, from 1: among the events a view key folded,
    /// or the inputs a projection key was given. Routes to one key share it.
    pub position: u64,
}

/// How a view folds one source's events, and what it emits for them. See
/// [the view module's example](crate::view#examples).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not fold `{S}`",
    label = "`{Self}` does not implement `Folds<{S}>`",
    note = "a view's `Sources` lists only the sources it implements `Folds` for"
)]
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
