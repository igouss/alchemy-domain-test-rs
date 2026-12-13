//! Compactions: an instance's history replaced by a roll-up of its state, and where the events it
//! replaces go.

use crate::block::{Name, StreamRef};
use crate::dynamic::{BatchVal, CompactionHandler, CompactionSpec, Fault, Val};
use crate::message::typed;
use crate::resources::Resources;
use crate::{Aggregate, Block, Defect, Envelope};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

/// What a compaction declares: the aggregate it compacts, and the roll-up
/// that replaces an instance's history with a few events that carry its
/// state, so its log stops growing (upstream's `Compaction.make`). A
/// compaction is a unit type, `struct BringForward;`, named by its value:
/// `.compact(&Account::at("a-1"), BringForward)`.
///
/// Where the events it replaces go, and when an instance compacts by
/// itself, is its implementation, as upstream's `toLayer` is: a type that
/// [`Compacts`] it, registered with
/// [`ModelBuilder::compaction`](crate::model::ModelBuilder::compaction).
///
/// Views and projections keep what they already built: a compaction tells
/// them nothing but the roll-up events, which they receive like any other
/// (and policies never do). A view key that already folded the events the
/// roll-up replaces never folds the roll-up.
///
/// It is named as [`#[derive(Block)]`](macro@crate::Block) names it.
/// See [the module's example](crate::rewrite#examples).
pub trait Compaction: Block + Sized + 'static {
    /// The aggregate whose instances it compacts.
    type Aggregate: Aggregate;

    /// The events that stand in for an instance's whole history, from its
    /// current state, its id and its version. Folding them from the initial
    /// state must give that state back: a compaction that would lose
    /// anything is refused with [`CompactionLossy`].
    fn rollup(
        state: &<Self::Aggregate as Aggregate>::State,
        id: &str,
        version: u64,
    ) -> Vec<<Self::Aggregate as Aggregate>::Event>;
}

/// A model's implementation of the compaction `C`: where the events its
/// roll-up replaces go, and when an instance compacts by itself. Each run of
/// the model builds its own, so the store it archives to is that run's.
/// See [the module's example](crate::rewrite#examples).
pub trait Compacts<C: Compaction>: 'static {
    /// Keep the events the roll-up replaces, before they are removed:
    /// anywhere, or nowhere (the default). Upstream runs it at least once
    /// per run of events, so make its writes idempotent.
    ///
    /// # Errors
    /// A defect: the events stay, and the caller dies with it.
    fn archive(&self, _batch: &Batch<'_, C::Aggregate>) -> Result<(), Defect> {
        Ok(())
    }

    /// Compact an instance by itself once it holds more than this many
    /// events since it last compacted (upstream's `after: { events }`, an
    /// option of the compaction's implementation). Each instance checks after
    /// its own commits, so one that never commits again keeps its events.
    /// `None` (the default): it compacts only when asked to.
    fn after_events(&self) -> Option<u64> {
        None
    }
}

/// The events a compaction is about to remove, oldest first.
/// See [the module's example](crate::rewrite#examples).
#[derive(Debug)]
#[non_exhaustive]
pub struct Batch<'a, A: Aggregate> {
    /// The instance being compacted.
    pub id: &'a str,
    /// Its stream: `Account/a-1`.
    pub stream: &'a str,
    /// Each event to remove, with where it was recorded, oldest first.
    pub events: Vec<(&'a A::Event, Envelope<'a>)>,
}

/// What accepting a compaction returns: the roll-up is committed, and the
/// events behind it are archived and removed. See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CompactReceipt {
    /// The stream that was compacted: `Account/a-1`.
    pub stream: StreamRef,
    /// The stream's version after the roll-up.
    pub version: u64,
    /// How many events the roll-up replaced.
    pub compacted: u64,
}

/// Folding the roll-up from the initial state did not give the instance's
/// state back, so nothing was compacted (upstream's `CompactionLossy`).
/// See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CompactionLossy {
    /// The aggregate's name: `Account` of `Account/a-1`.
    pub aggregate: String,
    /// The id of the instance whose state the roll-up would change.
    pub id: String,
    /// The name of the compaction refused.
    pub compaction: String,
}

impl fmt::Display for CompactionLossy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} would change the state of {}/{}: folding its roll-up from initial does not give the state back",
            self.compaction, self.aggregate, self.id
        )
    }
}

impl std::error::Error for CompactionLossy {}

struct BoundCompaction<C, H> {
    implementation: H,
    compaction: PhantomData<fn() -> C>,
}

impl<C: Compaction, H: Compacts<C>> CompactionHandler for BoundCompaction<C, H> {
    fn rollup(&self, state: &Val, id: &str, version: u64) -> Result<Vec<Val>, Fault> {
        let state = typed::<<C::Aggregate as Aggregate>::State>(state, "a state")?;
        Ok(C::rollup(state, id, version).into_iter().map(Val::new).collect())
    }

    fn archive(&self, batch: &BatchVal<'_>) -> Result<(), Defect> {
        let events = batch
            .events
            .iter()
            .map(|(event, envelope)| {
                typed::<<C::Aggregate as Aggregate>::Event>(event, "an event")
                    .map(|event| (event, *envelope))
            })
            .collect::<Result<_, _>>()
            .map_err(|fault| fault.to_string())?;
        self.implementation.archive(&Batch { id: batch.id, stream: batch.stream, events })
    }

    fn after_events(&self) -> Option<u64> {
        self.implementation.after_events()
    }
}

pub(crate) fn compaction_spec<C: Compaction, H: Compacts<C>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> CompactionSpec {
    let spec = CompactionSpec::new(
        Name::of_static(C::NAME),
        <C::Aggregate as Block>::NAME,
        move |resources| {
            let handler: Rc<dyn CompactionHandler> = Rc::new(BoundCompaction::<C, H> {
                implementation: make(resources),
                compaction: PhantomData,
            });
            Ok(handler)
        },
    );
    CompactionSpec { listing: spec.listing.typed::<C, C::Aggregate>(), ..spec }
}
