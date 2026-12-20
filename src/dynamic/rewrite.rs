//! Rewrites and compactions: changes to the events an instance already recorded.

use super::declared::Tags;
use super::{Fault, Key, Val};
use crate::Block;
use crate::Defect;
use crate::Envelope;
use crate::block::Name;
use crate::resources::Resources;
use std::rc::Rc;

/// What a rewrite does with one stored event, given its input: `Some` of the
/// same keeps it, `Some` of another replaces it, `None` removes it.
pub(crate) type RewriteEvent =
    Rc<dyn Fn(&Val, &Val, &Envelope<'_>) -> Result<Result<Option<Val>, Defect>, Fault>>;
/// Whether a rewrite, given its input, removes the instance.
pub(crate) type Deletes = Rc<dyn Fn(&Val) -> bool>;

/// What the model lists a rewrite or a compaction by: its key and the
/// aggregate it is for.
#[derive(Clone, Debug)]
pub(crate) struct Listing {
    pub block: Key,
    pub aggregate: Key,
}

impl Listing {
    fn named(name: impl Into<Name>, aggregate: impl Into<Name>) -> Listing {
        Listing { block: Key::named(name), aggregate: Key::named(aggregate) }
    }

    /// Lowered from `T` for the aggregate `A`.
    pub(crate) fn typed<T: Block + 'static, A: Block + 'static>() -> Listing {
        Listing { block: Key::of::<T>(), aggregate: Key::of::<A>() }
    }
}

/// The events a rewrite may change, paired with what it does to each one.
#[derive(Clone)]
pub(crate) struct EventRewrite {
    /// The events `apply` is given, by tag; it keeps the others.
    pub changes: Tags,
    /// What it does with each event it changes.
    pub apply: RewriteEvent,
}

/// A rewrite of one aggregate's instances: a story or a run gives it an input.
#[derive(Clone)]
pub(crate) struct RewriteSpec {
    pub(crate) listing: Listing,
    /// What it does with each event it changes; `None`: it changes none.
    pub(crate) event: Option<EventRewrite>,
    /// Whether, given its input, it removes the instance; `None`: it never does.
    pub(crate) deletes: Option<Deletes>,
}

impl std::fmt::Debug for RewriteSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RewriteSpec")
            .field("name", self.listing.block.name())
            .field("aggregate", self.listing.aggregate.name())
            .finish_non_exhaustive()
    }
}

impl RewriteSpec {
    /// A rewrite named `name` of the aggregate `aggregate`'s instances: it
    /// keeps every event unless `event` says otherwise, and removes no instance.
    pub(crate) fn new(name: impl Into<Name>, aggregate: impl Into<Name>) -> RewriteSpec {
        RewriteSpec { listing: Listing::named(name, aggregate), event: None, deletes: None }
    }

    /// What it does with each stored event of `changes`, given its input: `Some`
    /// event to store, `None` to remove it, or a defect (upstream's
    /// `InvalidRewrite`, a handler that returned nothing), which fails the
    /// rewrite and changes nothing.
    #[must_use]
    pub(crate) fn event(
        mut self,
        changes: Tags,
        apply: impl Fn(&Val, &Val, &Envelope<'_>) -> Result<Result<Option<Val>, Defect>, Fault>
        + 'static,
    ) -> RewriteSpec {
        self.event = Some(EventRewrite { changes, apply: Rc::new(apply) });
        self
    }

    /// Whether, given its input, it removes the instance: every event, its
    /// state and what it scheduled. A rewrite that may delete reaches whatever
    /// consumes any event of its aggregate.
    #[must_use]
    pub(crate) fn deletes(mut self, deletes: impl Fn(&Val) -> bool + 'static) -> RewriteSpec {
        self.deletes = Some(Rc::new(deletes));
        self
    }

    #[must_use]
    pub(crate) fn name(&self) -> &Name {
        self.listing.block.name()
    }
}

/// The events a compaction is about to remove, oldest first.
#[derive(Debug)]
pub(crate) struct BatchVal<'a> {
    pub id: &'a str,
    /// Its stream: `Account/a-1`.
    pub stream: &'a str,
    /// Each event to remove, with where it was recorded, oldest first.
    pub events: Vec<(&'a Val, Envelope<'a>)>,
}

pub(crate) trait CompactionHandler {
    /// The events that stand in for an instance's whole history, from its
    /// state, its id and its version.
    fn rollup(&self, state: &Val, id: &str, version: u64) -> Result<Vec<Val>, Fault>;

    /// Keep the events the roll-up replaces, before they are removed.
    ///
    /// # Errors
    /// A defect: the events stay, and the caller dies with it.
    fn archive(&self, batch: &BatchVal<'_>) -> Result<(), Defect>;

    /// Compact an instance by itself once it holds more than this many
    /// events since it last compacted, as it commits (upstream's
    /// `Compaction.Options` `after: { events }`, an option of its
    /// implementation). `None` (the default): only when asked to. Each run
    /// reads it once, from the handler it built.
    fn after_events(&self) -> Option<u64> {
        None
    }
}

/// Builds a compaction's handler for one run, over the run's resources.
pub(crate) type BuildCompaction =
    Rc<dyn Fn(&mut Resources) -> Result<Rc<dyn CompactionHandler>, Fault>>;

/// A compaction of one aggregate's instances.
#[derive(Clone)]
pub(crate) struct CompactionSpec {
    pub(crate) listing: Listing,
    pub(crate) build: BuildCompaction,
}

impl std::fmt::Debug for CompactionSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompactionSpec")
            .field("name", self.listing.block.name())
            .field("aggregate", self.listing.aggregate.name())
            .finish_non_exhaustive()
    }
}

impl CompactionSpec {
    pub(crate) fn new(
        name: impl Into<Name>,
        aggregate: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<Rc<dyn CompactionHandler>, Fault> + 'static,
    ) -> CompactionSpec {
        CompactionSpec { listing: Listing::named(name, aggregate), build: Rc::new(build) }
    }

    #[must_use]
    pub(crate) fn name(&self) -> &Name {
        self.listing.block.name()
    }
}
