use crate::aggregate::state_of;
use crate::aggregate::{Aggregate, Ref};
use crate::block::Name;
use crate::dynamic::Key;
use crate::dynamic::Related;
#[cfg(any(test, feature = "wasm"))]
use crate::dynamic::Val;
use crate::model::{ModelDef, NotInModel};
use crate::runtime::{Inner, RunKey};
use crate::saga::{Saga, SagaStatus, saga_status};
use crate::stream::{Entry, Stream};
use crate::time::Timestamp;
use crate::vault::Vault;
use crate::view::emission;
use crate::view::{Emission, View};
use std::any::TypeId;
use std::cell::Cell;

/// The whole model at one moment, as a model's rule or a query's handler reads it. A read of a
/// block the model does not hold finds nothing, and what read it dies of it once it returns:
/// `Verify` stops with the rule's death, a query dies.
#[derive(Clone, Copy)]
pub struct World<'a> {
    pub(crate) model: &'a ModelDef,
    pub(crate) inner: &'a Inner,
    /// The first block a read named that the model does not hold.
    misread: &'a Cell<Option<NotInModel>>,
}

impl std::fmt::Debug for World<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("World").finish_non_exhaustive()
    }
}

impl<'a> World<'a> {
    /// The model at one moment, each read of a block it does not hold kept in `misread`.
    pub(crate) fn new(
        model: &'a ModelDef,
        inner: &'a Inner,
        misread: &'a Cell<Option<NotInModel>>,
    ) -> World<'a> {
        World { model, inner, misread }
    }

    /// What `found` found, or nothing, keeping why when it is the first read that found nothing.
    fn held<T>(&self, found: Result<T, NotInModel>) -> Option<T> {
        found.map_err(|why| self.misread.set(Some(self.misread.take().unwrap_or(why)))).ok()
    }

    /// Every instance of an aggregate that recorded something, in the order each first did.
    pub fn instances<A: Aggregate>(
        &self,
        _: A,
    ) -> impl Iterator<Item = (Ref<A>, &'a A::State)> + 'a {
        let aggregate = self.held(self.model.aggregate_of(&Key::of::<A>(A::NAME)));
        self.inner
            .streams
            .iter()
            .filter(move |instance| Some(instance.aggregate) == aggregate)
            .filter_map(|instance| {
                Some((Ref::new(instance.id()), instance.state.downcast_ref::<A::State>()?))
            })
    }

    /// Every event the instances of an aggregate hold, each with its
    /// instance: the instances in the order each first recorded something,
    /// and each one's events in order (upstream's `events` of each instance
    /// a model's rule reads). A rewrite's changes are in it, and what it
    /// removed is not; a compaction's roll-up stands for what it replaced.
    pub fn events<A: Aggregate>(&self, _: A) -> impl Iterator<Item = (Ref<A>, &'a A::Event)> + 'a {
        let aggregate = self.held(self.model.aggregate_of(&Key::of::<A>(A::NAME)));
        (self.inner.streams.iter())
            .filter(move |instance| Some(instance.aggregate) == aggregate)
            .flat_map(|instance| {
                (instance.events.iter()).filter_map(|recorded| {
                    Some((Ref::new(instance.id()), recorded.event.downcast_ref::<A::Event>()?))
                })
            })
    }

    /// The story's vault: which subjects' keys are shredded.
    #[must_use]
    pub fn vault(&self) -> &'a Vault {
        &self.inner.vault
    }

    /// One instance's state: the initial state when it recorded nothing.
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        self.held(self.model.aggregate_of(&Key::of::<A>(A::NAME)));
        state_of(self.model, self.inner, instance)
    }

    /// One key of a view, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, _: V, key: &str) -> Option<&'a V::State> {
        self.held(self.model.view_of(&Key::of::<V>(V::NAME)))?;
        self.inner.view_state::<V>(key)
    }

    /// Every event a view key emitted, in order, each with the key's state after it.
    #[must_use]
    pub fn emitted<V: View>(&self, _: V, key: &str) -> Vec<Emission<V>> {
        if self.held(self.model.view_of(&Key::of::<V>(V::NAME))).is_none() {
            return Vec::new();
        }
        self.inner
            .emitted
            .get(&(Name::of_static(V::NAME), key.to_string()))
            .map_or_else(Vec::new, |log| log.iter().filter_map(emission::<V>).collect())
    }

    /// Every key of a view, in key order.
    pub fn views<V: View>(&self, _: V) -> impl Iterator<Item = (&'a str, &'a V::State)> + 'a {
        let held = self.held(self.model.view_of(&Key::of::<V>(V::NAME))).is_some();
        self.inner
            .views
            .iter()
            .filter(move |((name, _), _)| held && *name == V::NAME)
            .filter_map(|((_, key), state)| Some((key.as_str(), state.downcast_ref::<V::State>()?)))
    }

    /// Every entry appended to a stream key, in order.
    #[must_use]
    pub fn entries<St: Stream>(&self, _: St, key: &str) -> Vec<Entry<St>> {
        if self.held(self.model.stream_of(&Key::of::<St>(St::NAME))).is_none() {
            return Vec::new();
        }
        self.inner.entries_at::<St>(key)
    }

    /// Where a saga run is.
    #[must_use]
    pub fn saga<S: Saga>(&self, _: S, key: &str) -> SagaStatus<S::Output, S::Rejection> {
        if self.held(self.model.saga_of(&Key::of::<S>(S::NAME))).is_none() {
            return SagaStatus::NotStarted;
        }
        saga_status::<S>(self.inner.sagas.get(&RunKey::new(S::NAME, key)))
    }

    /// The time on the model's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.inner.now.into()
    }

    /// Every instance of the aggregate `aggregate` that recorded something,
    /// in the order each first did, with its state: for a model defined at
    /// run time, whose aggregates have no Rust type.
    #[cfg(any(test, feature = "wasm"))]
    pub(crate) fn aggregate_states(
        &self,
        aggregate: &str,
    ) -> impl Iterator<Item = (&'a str, &'a Val)> + 'a {
        let at = self.held(self.model.aggregate_of(&Key::named(aggregate.to_string())));
        self.inner
            .streams
            .iter()
            .filter(move |instance| Some(instance.aggregate) == at)
            .map(|instance| (instance.id(), &instance.state))
    }

    /// Whether `holds` is true of every choice of instances, one of each
    /// aggregate `over` names, in its order, no two the same: a relation.
    /// An aggregate named twice is two instances of it; two aggregates'
    /// instances are two, whatever their ids.
    pub(crate) fn every_choice(
        &self,
        over: &[(Name, Option<TypeId>)],
        holds: &dyn Fn(&[Related<'_>]) -> bool,
    ) -> bool {
        let lists: Vec<Vec<usize>> = over
            .iter()
            .map(|(name, ty)| {
                let aggregate = self.model.aggregate_of(&Key::of_spec(name, *ty)).ok();
                (self.inner.streams.iter().enumerate())
                    .filter(|(_, instance)| Some(instance.aggregate) == aggregate)
                    .map(|(at, _)| at)
                    .collect()
            })
            .collect();
        self.choose(&lists, &mut Vec::with_capacity(lists.len()), holds)
    }

    /// Each choice of the rest of `lists` after `chosen`, the instances
    /// (by their place among the streams) chosen so far.
    fn choose(
        &self,
        lists: &[Vec<usize>],
        chosen: &mut Vec<usize>,
        holds: &dyn Fn(&[Related<'_>]) -> bool,
    ) -> bool {
        let Some((first, rest)) = lists.split_first() else {
            let related: Vec<Related<'_>> = (chosen.iter())
                .map(|at| {
                    let instance = &self.inner.streams[*at];
                    Related { id: instance.id(), state: &instance.state }
                })
                .collect();
            return holds(&related);
        };
        first.iter().all(|at| {
            if chosen.contains(at) {
                return true;
            }
            chosen.push(*at);
            let held = self.choose(rest, chosen, holds);
            chosen.pop();
            held
        })
    }

    /// Every key of the view `view` that an event reached, in key order,
    /// with its state: for a model defined at run time.
    #[cfg(feature = "wasm")]
    pub(crate) fn view_states(&self, view: &str) -> impl Iterator<Item = (&'a str, &'a Val)> + 'a {
        let held = self.held(self.model.view_of(&Key::named(view.to_string()))).is_some();
        let view = view.to_string();
        self.inner
            .views
            .iter()
            .filter(move |((name, _), _)| held && **name == *view)
            .map(|((_, key), state)| (key.as_str(), state))
    }
}
