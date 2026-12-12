use crate::aggregate::state_of;
use crate::aggregate::{Aggregate, Ref};
use crate::dynamic::{Key, Name, Val};
use crate::model::{ModelDef, Related};
use crate::runtime::{Inner, RunKey};
use crate::saga::{Saga, SagaStatus, saga_status};
use crate::stream::{Entry, Stream, entries_of};
use crate::time::Timestamp;
use crate::vault::Vault;
use crate::view::emission;
use crate::view::{Emission, View};
use std::any::TypeId;

/// The whole model at one moment, as a model's rule reads it.
#[derive(Clone, Copy)]
pub struct World<'a> {
    pub(crate) model: &'a ModelDef,
    pub(crate) inner: &'a Inner,
}

impl std::fmt::Debug for World<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("World").finish_non_exhaustive()
    }
}

impl<'a> World<'a> {
    /// Every instance of an aggregate that recorded something, in the order each first did.
    pub fn instances<A: Aggregate>(
        &self,
        _: A,
    ) -> impl Iterator<Item = (Ref<A>, &'a A::State)> + 'a {
        let aggregate = self.model.aggregate_of(&Key::of::<A>(A::NAME)).ok();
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
        let aggregate = self.model.aggregate_of(&Key::of::<A>(A::NAME)).ok();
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
        state_of(self.model, self.inner, instance)
    }

    /// One key of a view, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, _: V, key: &str) -> Option<&'a V::State> {
        self.model.view_of(&Key::of::<V>(V::NAME)).ok()?;
        self.inner
            .views
            .get(&(Name::of_static(V::NAME), key.to_string()))
            .and_then(|state| state.downcast_ref::<V::State>())
    }

    /// Every event a view key emitted, in order, each with the key's state after it.
    #[must_use]
    pub fn emitted<V: View>(&self, _: V, key: &str) -> Vec<Emission<V>> {
        if self.model.view_of(&Key::of::<V>(V::NAME)).is_err() {
            return Vec::new();
        }
        self.inner
            .emitted
            .get(&(Name::of_static(V::NAME), key.to_string()))
            .map_or_else(Vec::new, |log| log.iter().filter_map(emission::<V>).collect())
    }

    /// Every key of a view, in key order.
    pub fn views<V: View>(&self, _: V) -> impl Iterator<Item = (&'a str, &'a V::State)> + 'a {
        let held = self.model.view_of(&Key::of::<V>(V::NAME)).is_ok();
        self.inner
            .views
            .iter()
            .filter(move |((name, _), _)| held && *name == V::NAME)
            .filter_map(|((_, key), state)| Some((key.as_str(), state.downcast_ref::<V::State>()?)))
    }

    /// Every entry appended to a stream key, in order.
    #[must_use]
    pub fn entries<St: Stream>(&self, _: St, key: &str) -> Vec<Entry<St>> {
        if self.model.stream_of(&Key::of::<St>(St::NAME)).is_err() {
            return Vec::new();
        }
        self.inner
            .entries
            .get(&(Name::of_static(St::NAME), key.to_string()))
            .map_or_else(Vec::new, |log| entries_of::<St>(log))
    }

    /// Where a saga run is: `NotStarted` for a saga that is not the model's.
    #[must_use]
    pub fn saga<S: Saga>(&self, _: S, key: &str) -> SagaStatus<S::Output, S::Rejection> {
        if self.model.saga_of(&Key::of::<S>(S::NAME)).is_err() {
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
    pub fn aggregate_states(
        &self,
        aggregate: &str,
    ) -> impl Iterator<Item = (&'a str, &'a Val)> + 'a {
        let at = self.model.aggregate_index(aggregate);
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
    pub fn view_states(&self, view: &str) -> impl Iterator<Item = (&'a str, &'a Val)> + 'a {
        let view = view.to_string();
        self.inner
            .views
            .iter()
            .filter(move |((name, _), _)| **name == *view)
            .map(|((_, key), state)| (key.as_str(), state))
    }
}
