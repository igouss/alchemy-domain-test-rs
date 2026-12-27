use crate::Aggregate;
use crate::Command;
use crate::Story;
use crate::aggregate::Ref;
use crate::context::CarriesFor;
use crate::dynamic::{Advance, Key, Val};
use crate::rewrite::{Compaction, Rewrite, RewriteOptions};
use crate::story::{After, DynStory, Quietly, Revision, Sending, StreamId, WhiteBox};
use crate::time::ClockAt;
use std::time::Duration;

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

    /// The next step (a rewrite, compaction, command, or clock move), done
    /// quietly, or a secondary aggregate or stream whose subsequent commits
    /// need not be asserted with `then`.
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

    /// [`Story::when`], quietly: events committed during this step need no
    /// `then`, while prior unasserted events, rejections, deaths, defects, and
    /// unanswered calls remain strictly checked.
    pub fn when<C: Command>(self, command: C) -> Story<WhiteBox, After<C>, X>
    where
        X: CarriesFor<C::Context, C>,
    {
        let carried = Some(self.0.carried_by::<C>());
        self.0.then_do(|steps| steps.send_quiet(Sending::of(command), None, carried))
    }

    /// [`Story::when_as`], quietly.
    pub fn when_as<C: Command>(
        self,
        command_id: impl Into<String>,
        command: C,
    ) -> Story<WhiteBox, After<C>, X>
    where
        X: CarriesFor<C::Context, C>,
    {
        let (command_id, carried) = (Some(command_id.into()), Some(self.0.carried_by::<C>()));
        self.0.then_do(|steps| steps.send_quiet(Sending::of(command), command_id, carried))
    }

    /// [`Story::clock`], quietly.
    pub fn clock(self, at: impl Into<ClockAt>) -> Story<WhiteBox, L, X> {
        self.0.then_do(|steps| steps.clock_quiet(at))
    }

    /// [`Story::advance`], quietly.
    pub fn advance(self, by: Duration) -> Story<WhiteBox, L, X> {
        self.0.then_do(|steps| steps.advance_quiet(Advance::from(by)))
    }

    /// Ignore unasserted events committed on `instance` after this point.
    /// Earlier unasserted events and explicit `then` assertions still apply.
    pub fn stream<A: Aggregate>(
        self,
        instance: impl std::borrow::Borrow<Ref<A>>,
    ) -> Story<WhiteBox, L, X> {
        let stream = StreamId::of(instance.borrow());
        self.0.then_do(|steps| steps.quiet_stream(stream))
    }

    /// Ignore unasserted events committed on any instance of `A` after this
    /// point. Earlier unasserted events and explicit `then` assertions still apply.
    pub fn aggregate<A: Aggregate>(self, _: A) -> Story<WhiteBox, L, X> {
        self.0.then_do(|steps| steps.quiet_aggregate(Key::of::<A>()))
    }
}
