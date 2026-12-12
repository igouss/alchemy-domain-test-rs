//! Projections and streams: what a model hands outside itself.

use super::declared::Tags;
use super::view::{DeliveryVal, KeysOf, by_source_id};
use super::{Fault, ReadGuard, Val};
use crate::aggregate::Envelope;
use crate::block::{Name, Origin, StreamRef};
use crate::message::Defect;
use crate::resources::Resources;
use crate::stream::StreamWrites;
use crate::time::Timestamp;
use crate::view::To;
use std::any::TypeId;
use std::rc::Rc;

/// A keyed, append-only log a projection writes: its name, the Rust type
/// it was lowered from, and who may read it. Two are the same stream when
/// their names and types are.
#[derive(Clone, Debug)]
pub struct StreamSpec {
    pub(crate) name: Name,
    pub(crate) ty: Option<TypeId>,
    /// Who may read it, judged on a key's latest entry.
    pub(crate) guard: ReadGuard<EntryVal>,
}

impl PartialEq for StreamSpec {
    fn eq(&self, other: &StreamSpec) -> bool {
        self.name == other.name && self.ty == other.ty
    }
}

impl Eq for StreamSpec {}

impl StreamSpec {
    /// A stream named `name`, that anyone reads.
    pub fn new(name: impl Into<Name>) -> StreamSpec {
        StreamSpec { name: name.into(), ty: None, guard: ReadGuard::new() }
    }

    /// Who may read it: a client's read is judged on the key's latest entry.
    #[must_use]
    pub fn guarded(mut self, guard: ReadGuard<EntryVal>) -> StreamSpec {
        self.guard = guard;
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}

/// One input a projection handles: an event, the key it was routed to, and
/// where it came from.
#[derive(Debug)]
pub struct InputVal<'a> {
    /// The key it was routed to.
    pub key: &'a str,
    /// The route that brought it here, if named.
    pub route: Option<&'a str>,
    /// The instance (or the view key) the event came from.
    pub source: &'a StreamRef,
    /// The event to consume, as its source recorded or emitted it.
    pub event: &'a Val,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: &'a Val,
    /// Where the event was recorded.
    pub envelope: Envelope<'a>,
    /// Its place in its key's input log, from 1.
    pub position: u64,
}

/// One input a projection was given earlier, whose history a rewrite has
/// since changed: what it was, and what it is now. A row of its key's input
/// log the rewrite added, an input per route the key had or has.
#[derive(Debug)]
pub struct RewrittenVal<'a> {
    /// The key it was routed to.
    pub key: &'a str,
    /// The route it took, if named.
    pub route: Option<&'a str>,
    /// The instance (or the view key) the event came from.
    pub source: &'a StreamRef,
    /// Where the event was recorded, as the projection was given it.
    pub envelope: Envelope<'a>,
    /// The event as it was given; `None`: the rewrite moved it to this route.
    pub before: Option<&'a Val>,
    /// The event as it is now; `None`: the key is no longer given it on this route.
    pub after: Option<&'a Val>,
    /// The source's state after the event as it is now; `None` when the event is gone.
    pub state: Option<&'a Val>,
    /// The row's place in its key's input log, from 1: after every input the
    /// key was given before the rewrite.
    pub position: u64,
}

/// A projection as one run holds it: it handles each input of its source
/// at an index, and follows the rewritten ones of each source it follows.
pub trait ProjectionHandler {
    /// Handle one input of the source at `source`: `Ok(Err(defect))` fails
    /// the story.
    ///
    /// # Errors
    /// The host's fault, which halts the run.
    fn project(
        &self,
        source: usize,
        input: &InputVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault>;

    /// How this run's handler follows the rewrites of the source at
    /// `source` (upstream's `rewrite` handler), or `None` when it does not.
    /// A projection a rewrite of the model reaches through a source it does
    /// not follow refuses the run as it builds its handlers (upstream's
    /// `MissingRewriteHandler`).
    fn rewriter(&self, source: usize) -> Option<Rewriter<'_>>;
}

/// Follows one input a rewrite changed: `Ok(Err(defect))` fails the story;
/// `Err(fault)` is the host's fault, which halts the run.
pub type Rewriter<'a> =
    Box<dyn Fn(&RewrittenVal<'_>, &mut StreamWrites) -> Result<Result<(), Defect>, Fault> + 'a>;

/// Builds a projection's handler for one run, over the run's resources.
pub type BuildProjection = Rc<dyn Fn(&mut Resources) -> Result<Rc<dyn ProjectionHandler>, Fault>>;

/// One source a projection consumes: which events, and the keys each goes to.
#[derive(Clone)]
pub struct ProjectionSourceSpec {
    pub(crate) origin: Origin,
    /// The Rust type of the source it was lowered from.
    pub(crate) ty: Option<TypeId>,
    /// The events it consumes, by tag.
    pub(crate) on: Tags,
    pub(crate) keys: KeysOf,
}

impl std::fmt::Debug for ProjectionSourceSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionSourceSpec").field("origin", &self.origin).finish_non_exhaustive()
    }
}

impl ProjectionSourceSpec {
    /// A source it consumes: every event, keyed by the source's id, unless
    /// said otherwise.
    #[must_use]
    pub fn new(origin: Origin) -> ProjectionSourceSpec {
        ProjectionSourceSpec { origin, ty: None, on: Tags::Any, keys: by_source_id() }
    }

    /// The events it consumes, by tag (upstream's projection `on`). Without
    /// it, every event: a rewrite of the source's events reaches the
    /// projection whatever they are.
    #[must_use]
    pub fn on<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> ProjectionSourceSpec {
        self.on = Tags::of(tags);
        self
    }

    /// The keys (and routes) an input goes to.
    #[must_use]
    pub fn keys(
        mut self,
        keys: impl Fn(&DeliveryVal<'_>) -> Result<Vec<To>, Fault> + 'static,
    ) -> ProjectionSourceSpec {
        self.keys = Rc::new(keys);
        self
    }
}

/// A projection: its name, the sources it consumes, the streams it writes,
/// and how each run builds its handler.
#[derive(Clone)]
pub struct ProjectionSpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    pub(crate) sources: Vec<ProjectionSourceSpec>,
    pub(crate) writes: Vec<StreamSpec>,
    pub(crate) build: BuildProjection,
}

impl std::fmt::Debug for ProjectionSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionSpec")
            .field("name", &self.name)
            .field("sources", &self.sources)
            .finish_non_exhaustive()
    }
}

impl ProjectionSpec {
    /// A projection named `name`, whose handler each run builds with `build`.
    pub fn new(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<Rc<dyn ProjectionHandler>, Fault> + 'static,
    ) -> ProjectionSpec {
        ProjectionSpec {
            name: name.into(),
            ty: None,
            sources: Vec::new(),
            writes: Vec::new(),
            build: Rc::new(build),
        }
    }

    /// A source it consumes: its handler is told the source's index.
    #[must_use]
    pub fn source(mut self, source: ProjectionSourceSpec) -> ProjectionSpec {
        self.sources.push(source);
        self
    }

    /// A stream it writes. Each stream has exactly one writer.
    #[must_use]
    pub fn writes(mut self, stream: StreamSpec) -> ProjectionSpec {
        if !self.writes.contains(&stream) {
            self.writes.push(stream);
        }
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}

/// One entry of a stream key, as the runtime keeps it.
#[derive(Clone, Debug)]
pub struct EntryVal {
    /// The event the projection appended to the key.
    pub event: Val,
    /// Its number on the key, from 1.
    pub seq: u64,
    /// When the input it was appended for was recorded.
    pub at: Timestamp,
}
