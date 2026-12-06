//! Rewrites and compactions: changes to the events an instance already recorded.

use super::declared::Tags;
use super::{Fault, Name, Val};
use crate::aggregate::Envelope;
use crate::message::Defect;
use crate::resources::Resources;
use std::any::TypeId;
use std::rc::Rc;

/// What a rewrite does with one stored event, given its input: `Some` of the
/// same keeps it, `Some` of another replaces it, `None` removes it.
pub type RewriteEvent =
    Rc<dyn Fn(&Val, &Val, &Envelope<'_>) -> Result<Result<Option<Val>, Defect>, Fault>>;
/// Whether a rewrite, given its input, removes the instance.
pub type Deletes = Rc<dyn Fn(&Val) -> bool>;

/// A rewrite of one aggregate's instances: a story or a run gives it an input.
#[derive(Clone)]
pub struct RewriteSpec {
    pub(crate) name: Name,
    pub(crate) aggregate: Name,
    /// The Rust type of the aggregate it was lowered for.
    pub(crate) aggregate_ty: Option<TypeId>,
    /// The Rust type it was lowered from: its input.
    pub(crate) ty: Option<TypeId>,
    /// The events `event` is given, by tag; it keeps the others.
    pub(crate) changes: Tags,
    /// What it does with each event it changes; `None`: it changes none.
    pub(crate) event: Option<RewriteEvent>,
    /// Whether, given its input, it removes the instance; `None`: it never does.
    pub(crate) deletes: Option<Deletes>,
}

impl RewriteSpec {
    /// A rewrite named `name` of the aggregate `aggregate`'s instances: it
    /// keeps every event unless `event` says otherwise, and removes no instance.
    pub fn new(name: impl Into<Name>, aggregate: impl Into<Name>) -> RewriteSpec {
        RewriteSpec {
            name: name.into(),
            aggregate: aggregate.into(),
            aggregate_ty: None,
            ty: None,
            changes: Tags::Any,
            event: None,
            deletes: None,
        }
    }

    /// What it does with each stored event, given its input: `Some` event
    /// to store, `None` to remove it, or a defect (upstream's
    /// `InvalidRewrite`, a handler that returned nothing), which fails the
    /// rewrite and changes nothing.
    #[must_use]
    pub fn event(
        mut self,
        event: impl Fn(&Val, &Val, &Envelope<'_>) -> Result<Result<Option<Val>, Defect>, Fault>
        + 'static,
    ) -> RewriteSpec {
        self.event = Some(Rc::new(event));
        self
    }

    /// The events it may change, by tag (upstream's rewrite `events`, a
    /// handler per tag): `event` is given only those, and keeps the others.
    /// A projection whose source it reaches through them must follow
    /// rewrites (see [`ProjectionHandler::follows`](super::ProjectionHandler::follows)).
    /// Without it, every event: it reaches whatever consumes the aggregate.
    #[must_use]
    pub fn changes<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> RewriteSpec {
        self.changes = Tags::of(tags);
        self
    }

    /// Whether, given its input, it removes the instance: every event, its
    /// state and what it scheduled. A rewrite that may delete reaches whatever
    /// consumes any event of its aggregate.
    #[must_use]
    pub fn deletes(mut self, deletes: impl Fn(&Val) -> bool + 'static) -> RewriteSpec {
        self.deletes = Some(Rc::new(deletes));
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}

/// The events a compaction is about to remove, oldest first.
pub struct BatchVal<'a> {
    /// The instance being compacted.
    pub id: &'a str,
    /// Its stream: `Account/a-1`.
    pub stream: &'a str,
    pub events: Vec<(&'a Val, Envelope<'a>)>,
}

/// A compaction as one run holds it.
pub trait CompactionHandler {
    /// The events that stand in for an instance's whole history, from its
    /// state, its id and its version.
    ///
    /// # Errors
    /// A [`Fault`] of the host.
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
pub type BuildCompaction = Rc<dyn Fn(&mut Resources) -> Result<Rc<dyn CompactionHandler>, Fault>>;

/// A compaction of one aggregate's instances.
#[derive(Clone)]
pub struct CompactionSpec {
    pub(crate) name: Name,
    pub(crate) aggregate: Name,
    /// The Rust type of the aggregate it was lowered for.
    pub(crate) aggregate_ty: Option<TypeId>,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    pub(crate) build: BuildCompaction,
}

impl CompactionSpec {
    /// A compaction named `name` of the aggregate `aggregate`'s instances,
    /// whose handler each run builds with `build`.
    pub fn new(
        name: impl Into<Name>,
        aggregate: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<Rc<dyn CompactionHandler>, Fault> + 'static,
    ) -> CompactionSpec {
        CompactionSpec {
            name: name.into(),
            aggregate: aggregate.into(),
            aggregate_ty: None,
            ty: None,
            build: Rc::new(build),
        }
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}
