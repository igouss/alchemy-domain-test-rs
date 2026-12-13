//! Views: read models keyed by what they are about. A [`View`] folds the
//! events of aggregates and of other views ([`Folds`]), and can emit events
//! of its own ([`Emitted`]), which other views fold and policies react to.

pub(crate) mod fold;

use crate::Aggregate;
use crate::aggregate::Ref;
use crate::block::list::{List, Takes};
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
        message = "`{V}` does not fold each of its `Sources`",
        label = "each of its `Sources` is a source it `Folds`",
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

#[diagnostic::do_not_recommend]
impl<V, T: List<ViewSources<V>>> sealed::FoldedBy<V> for T {
    fn sources() -> Vec<ViewSourceSpec> {
        let mut sources = ViewSources(Vec::new(), PhantomData);
        T::list(&mut sources);
        sources.0
    }
}

/// A view, lowered. A source listed twice is the model's problem, as
/// hosting finds it in any view.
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
