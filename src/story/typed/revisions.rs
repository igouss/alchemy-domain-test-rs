use crate::Story;
use crate::aggregate::Ref;
use crate::dynamic::{Key, Val};
use crate::rewrite::{Compaction, Rewrite, RewriteOptions};
use crate::story::{DynStory, Quietly, Revision, StreamId, WhiteBox};

fn rewrite_step<R: Rewrite>(
    instance: &Ref<R::Aggregate>,
    rewrite: R,
    options: RewriteOptions,
    quietly: bool,
) -> impl FnOnce(DynStory) -> DynStory {
    let stream = StreamId::of(instance);
    let revision = Revision::Rewrite { key: Key::of::<R>(), input: Val::new(rewrite), options };
    move |steps| steps.revise_on(stream, revision, quietly)
}

fn compact_step<C: Compaction>(
    instance: &Ref<C::Aggregate>,
    quietly: bool,
) -> impl FnOnce(DynStory) -> DynStory {
    let stream = StreamId::of(instance);
    let revision = Revision::Compact { key: Key::of::<C>() };
    move |steps| steps.revise_on(stream, revision, quietly)
}

impl<R, L, X> Story<R, L, X> {
    /// Run a rewrite on one instance (upstream's `Story.rewrite`): its events
    /// and state, then every view and projection built from it, are
    /// rewritten. The story fails when the rewrite would break one of the
    /// aggregate's invariants. A `then` after it sees only events committed
    /// later: what earlier `then`s saw stays seen, as it now reads.
    pub fn rewrite<W: Rewrite>(
        self,
        instance: impl std::borrow::Borrow<Ref<W::Aggregate>>,
        rewrite: W,
    ) -> Story<WhiteBox, L, X> {
        self.rewrite_with(instance, rewrite, RewriteOptions::default())
    }

    /// [`rewrite`](Self::rewrite), with its options: the id it runs under
    /// (by default the step's own, `story:<step>`).
    pub fn rewrite_with<W: Rewrite>(
        self,
        instance: impl std::borrow::Borrow<Ref<W::Aggregate>>,
        rewrite: W,
        options: RewriteOptions,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(rewrite_step(instance.borrow(), rewrite, options, false))
    }

    /// Compact one instance now (upstream's `Story.compact`) with the
    /// model's compaction `C`, as the run built it. The story fails when the
    /// roll-up would lose state. A `then` after it sees the roll-up's events.
    pub fn compact<C: Compaction>(
        self,
        instance: impl std::borrow::Borrow<Ref<C::Aggregate>>,
        _: C,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(compact_step::<C>(instance.borrow(), false))
    }

    /// The next step, a rewrite or a compaction, done quietly (upstream's
    /// `quietly`): the `then`s after it see nothing of it, neither the
    /// events it changed nor a roll-up, as if it had always been so.
    pub fn quietly(self) -> Quietly<Self> {
        Quietly(self)
    }
}

impl<R, L, X> Quietly<Story<R, L, X>> {
    /// [`Story::rewrite`], quietly.
    pub fn rewrite<W: Rewrite>(
        self,
        instance: impl std::borrow::Borrow<Ref<W::Aggregate>>,
        rewrite: W,
    ) -> Story<WhiteBox, L, X> {
        self.rewrite_with(instance, rewrite, RewriteOptions::default())
    }

    /// [`Story::rewrite_with`], quietly.
    pub fn rewrite_with<W: Rewrite>(
        self,
        instance: impl std::borrow::Borrow<Ref<W::Aggregate>>,
        rewrite: W,
        options: RewriteOptions,
    ) -> Story<WhiteBox, L, X> {
        self.0.then_do(rewrite_step(instance.borrow(), rewrite, options, true))
    }

    /// [`Story::compact`], quietly.
    pub fn compact<C: Compaction>(
        self,
        instance: impl std::borrow::Borrow<Ref<C::Aggregate>>,
        _: C,
    ) -> Story<WhiteBox, L, X> {
        self.0.then_do(compact_step::<C>(instance.borrow(), true))
    }
}
