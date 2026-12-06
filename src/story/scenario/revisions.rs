//! A story's steps that revise recorded events: `rewrite` and `compact`,
//! loud or [`quietly`](Scenario::quietly).

use crate::aggregate::Ref;
use crate::dynamic::{Key, Name, Val};
use crate::rewrite::{Compaction, Rewrite, RewriteOptions};
use crate::story::{DynScenario, Quietly, RewriteStep, StreamId};

use super::Scenario;

/// A rewrite step of `R` on an instance.
fn rewrite_step<R: Rewrite>(
    instance: &Ref<R::Aggregate>,
    rewrite: R,
    options: RewriteOptions,
    quietly: bool,
) -> impl FnOnce(DynScenario) -> DynScenario {
    let step = RewriteStep {
        stream: StreamId::of(instance),
        rewrite: Name::of_static(R::NAME),
        key: Key::of::<R>(),
        input: Val::new(rewrite),
        options,
        quietly,
    };
    move |steps| steps.rewrite_on(step)
}

/// A compaction step of `C` on an instance.
fn compact_step<C: Compaction>(
    instance: &Ref<C::Aggregate>,
    quietly: bool,
) -> impl FnOnce(DynScenario) -> DynScenario {
    let stream = StreamId::of(instance);
    move |steps| steps.compact_on(stream, Name::of_static(C::NAME), Key::of::<C>(), quietly)
}

impl<Last> Scenario<Last> {
    /// Run a rewrite on one instance (upstream's `Story.rewrite`): its events
    /// and state, then every view and projection built from it, are
    /// rewritten. The story fails when the rewrite would break one of the
    /// aggregate's invariants. A `then` after it sees only events committed
    /// later: what earlier `then`s saw stays seen, as it now reads.
    pub fn rewrite<R: Rewrite>(self, instance: &Ref<R::Aggregate>, rewrite: R) -> Self {
        self.rewrite_with(instance, rewrite, RewriteOptions::default())
    }

    /// [`rewrite`](Self::rewrite), with its options: the id it runs under
    /// (by default the step's own, `story:<step>`).
    pub fn rewrite_with<R: Rewrite>(
        self,
        instance: &Ref<R::Aggregate>,
        rewrite: R,
        options: RewriteOptions,
    ) -> Self {
        self.then_do(rewrite_step(instance, rewrite, options, false))
    }

    /// Compact one instance now (upstream's `Story.compact`) with the
    /// model's compaction `C`, as the run built it. The story fails when the
    /// roll-up would lose state. A `then` after it sees the roll-up's events.
    pub fn compact<C: Compaction>(self, instance: &Ref<C::Aggregate>) -> Self {
        self.then_do(compact_step::<C>(instance, false))
    }

    /// The next step, a rewrite or a compaction, done quietly (upstream's
    /// `quietly`): the `then`s after it see nothing of it, neither the
    /// events it changed nor a roll-up, as if it had always been so.
    pub fn quietly(self) -> Quietly<Self> {
        Quietly(self)
    }
}

impl<Last> Quietly<Scenario<Last>> {
    /// [`Scenario::rewrite`], quietly.
    pub fn rewrite<R: Rewrite>(self, instance: &Ref<R::Aggregate>, rewrite: R) -> Scenario<Last> {
        self.rewrite_with(instance, rewrite, RewriteOptions::default())
    }

    /// [`Scenario::rewrite_with`], quietly.
    pub fn rewrite_with<R: Rewrite>(
        self,
        instance: &Ref<R::Aggregate>,
        rewrite: R,
        options: RewriteOptions,
    ) -> Scenario<Last> {
        self.0
            .then_do(rewrite_step(instance, rewrite, options, true))
    }

    /// [`Scenario::compact`], quietly.
    pub fn compact<C: Compaction>(self, instance: &Ref<C::Aggregate>) -> Scenario<Last> {
        self.0.then_do(compact_step::<C>(instance, true))
    }
}
