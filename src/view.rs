//! Views: read models keyed by what they are about. A [`View`] folds the
//! events of aggregates and of other views ([`Folds`]), and can emit events
//! of its own ([`Emitted`]), which other views fold and policies react to.
//!
//! # Examples
//!
//! A view keyed by owner rather than by account ([`To`]), which emits an
//! event each time an owner opens another account, and a view of those
//! events ([`Emitted`]):
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::DefinitionError;
//! # use bank_domain::{Account, AccountEvent};
//! use alchemy_domain_test::aggregate::Ref;
//! use alchemy_domain_test::view::{Emitted, To};
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! enum OwnerEvent { OpenedAnother { accounts: u32 } }
//!
//! #[derive(Debug, View)]
//! #[view(state = u32, event = OwnerEvent, sources(Account))]
//! struct AccountsByOwner;
//!
//! impl Folds<Account> for AccountsByOwner {
//!     fn keys(_: &Ref<Account>, event: &AccountEvent, (): &()) -> Vec<To> {
//!         match event {
//!             AccountEvent::AccountOpened { owner, .. } => vec![To::key(owner.as_str())],
//!             _ => Vec::new(),
//!         }
//!     }
//!     fn fold(accounts: u32, _: &Fold<'_, Account>) -> u32 {
//!         accounts + 1
//!     }
//!     fn emit(_: &Fold<'_, Account>, _: &u32, after: &u32) -> Vec<OwnerEvent> {
//!         (*after > 1).then_some(OwnerEvent::OpenedAnother { accounts: *after }).into_iter().collect()
//!     }
//! }
//!
//! /// How many times each owner opened another account.
//! #[derive(Debug, View)]
//! #[view(state = u32, sources(Emitted<AccountsByOwner>))]
//! struct Openings;
//!
//! impl Folds<Emitted<AccountsByOwner>> for Openings {
//!     fn fold(openings: u32, _: &Fold<'_, Emitted<AccountsByOwner>>) -> u32 {
//!         openings + 1
//!     }
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let bank = Model::builder("Bank").aggregate(Account).view(AccountsByOwner).view(Openings);
//!     Story::new()
//!         .given(&Account::at("a-1"), [AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "t-1" }])
//!         .given(&Account::at("a-2"), [AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "t-1" }])
//!         .view(AccountsByOwner, "sam", 2)
//!         .emitted(AccountsByOwner, "sam", [OwnerEvent::OpenedAnother { accounts: 2 }])
//!         .view(Openings, "sam", 1)
//!         .check_on(&InMemory::new(bank.build()?));
//!     Ok(())
//! }
//! ```

pub(crate) mod fold;

use crate::Aggregate;
use crate::aggregate::Ref;
use crate::block::list::tuples;
use crate::block::{Name, Origin};
use crate::dynamic::{DeliveryVal, Fault, FoldVal, Val, ViewSourceSpec, ViewSpec};
use crate::message::typed;
use crate::runtime::EmissionVal;
use crate::{Fold, Folds, View};
use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;

pub(crate) use sealed::Source;

/// What the runtime reads of a `Source` and of a view's `Sources`, and why
/// no other crate can implement them (the sealed-trait pattern: the trait is
/// public, the module that holds it is not).
pub(crate) mod sealed {
    use crate::Message;
    use crate::block::Origin;
    use crate::dynamic::ViewSourceSpec;
    use std::any::TypeId;

    /// A view `V`'s `Sources`: each a source `V` folds.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a list of sources `{V}` folds",
        label = "a view's `Sources` is a tuple",
        note = "a view's `Sources` is a tuple of the sources it implements `Folds` for: `(Account,)`, `(Account, Emitted<Orders>)`, up to twelve, or `()`"
    )]
    pub trait FoldedBy<V> {
        /// Each, in order, lowered with how `V` folds it.
        fn sources() -> Vec<ViewSourceSpec>;
    }

    /// What views fold and policies react to: an `Aggregate`'s events, or a
    /// view's emitted events (`Emitted`). Each event comes with the state of
    /// its source after it: a view's state, or `()` for an aggregate.
    ///
    /// It is sealed: every aggregate is a source, and so is `Emitted<V>`
    /// for every view `V`; nothing else is.
    pub trait Source: 'static {
        /// The events it carries: the aggregate's recorded ones, or the view's emitted ones.
        type Event: Message;
        /// The state the source carries with each event.
        type State: Message;

        /// Where the events come from: the aggregate, or the view that emits them.
        fn origin() -> Origin;
        /// The type of the block the events come from: the aggregate, or the
        /// view that emits them. The model's block of the source's name must be of it.
        fn block_type() -> TypeId;
    }
}

impl<A: Aggregate> Source for A {
    type Event = <A as Aggregate>::Event;
    type State = ();

    fn origin() -> Origin {
        Origin::Aggregate(Name::of_static(A::NAME))
    }
    fn block_type() -> TypeId {
        TypeId::of::<A>()
    }
}

/// The events a view emits, as a source of other views and of policies, as
/// in [the module's example](crate::view#examples).
#[derive(Debug)]
pub struct Emitted<V>(PhantomData<fn() -> V>);

impl<V: View> Emitted<V> {
    /// The view key whose emitted events these are.
    #[must_use]
    pub fn at(key: impl Into<String>) -> Ref<Emitted<V>> {
        Ref::new(key)
    }
}

impl<V: View> Source for Emitted<V> {
    type Event = V::Event;
    type State = V::State;

    fn origin() -> Origin {
        Origin::View(Name::of_static(V::NAME))
    }
    fn block_type() -> TypeId {
        TypeId::of::<V>()
    }
}

/// A view key an event goes to, through a named route or none.
///
/// A view that folds a source through several routes (a trade reaching both
/// its buyer's and its seller's key, say) gives each target its route: the
/// fold and the emission see which route they run for. Routes to the same key
/// run one after another, in the order given; keys run in the order they first appear.
/// See [the module's example](crate::view#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct To {
    /// The key the event goes to, which its consumer keeps state or order by.
    pub key: String,
    /// The named route it goes through, which the consumer is told; `None` for none.
    pub route: Option<Name>,
}

impl To {
    /// A key, through no named route.
    #[must_use]
    pub fn key(key: impl Into<String>) -> To {
        To { key: key.into(), route: None }
    }
    /// A key, through the route named `route`.
    #[must_use]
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

/// One event a view key emitted, with the key's state after the fold that
/// emitted it: what a rule reads with
/// [`World::emitted`](crate::model::World::emitted). See [the module's
/// example](crate::view#examples).
#[non_exhaustive]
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
impl<V: View> Eq for Emission<V>
where
    V::Event: Eq,
    V::State: Eq,
{
}

pub(crate) fn parts<'v, S: Source>(
    event: &'v Val,
    state: &'v Val,
) -> Result<(&'v S::Event, &'v S::State), Fault> {
    Ok((typed(event, "an event")?, typed(state, "a source's state")?))
}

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

macro_rules! folded_by {
    ($($s:ident)*) => {
        impl<V: $(Folds<$s> +)*, $($s: Source),*> sealed::FoldedBy<V> for ($($s,)*) {
            fn sources() -> Vec<ViewSourceSpec> {
                vec![$(view_source::<V, $s>()),*]
            }
        }
    };
}

tuples!(folded_by);

/// A source listed twice is the model's problem, as hosting finds it in any view.
pub(crate) fn view_spec<V: View>() -> ViewSpec {
    ViewSpec {
        ty: Some(TypeId::of::<V>()),
        sources: <V::Sources as sealed::FoldedBy<V>>::sources(),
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
