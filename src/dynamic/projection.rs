//! Projections and streams: what a model hands outside itself.

use super::declared::Tags;
use super::view::{DeliveryVal, KeysOf, by_source_id};
use super::{Fault, ReadGuard, Val, ValidatedRead};
use crate::Defect;
use crate::Envelope;
use crate::Timestamp;
use crate::block::{Name, Origin, StreamRef};
use crate::projection::RewriteChange;
use crate::resources::Resources;
use crate::stream::StreamWrites;
use crate::view::To;
use std::any::TypeId;
use std::rc::Rc;

/// A checked stream in a built model: its read guard, if any, is validated.
#[derive(Clone, Debug)]
pub(crate) struct StreamDef {
    pub(crate) name: Name,
    pub(crate) ty: Option<TypeId>,
    /// Who may read it, judged on a key's latest entry.
    pub(crate) guard: Option<ValidatedRead<EntryVal>>,
}

/// A keyed, append-only log a projection writes. Two are the same stream
/// when their names and types are.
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

    #[must_use]
    pub(crate) fn guarded(mut self, guard: ReadGuard<EntryVal>) -> StreamSpec {
        self.guard = guard;
        self
    }
}

#[derive(Debug)]
pub(crate) struct InputVal<'a> {
    pub key: &'a str,
    /// The route that brought it here, if named.
    pub route: Option<&'a str>,
    /// The instance (or the view key) the event came from.
    pub source: &'a StreamRef,
    /// The event to consume, as its source recorded or emitted it.
    pub event: &'a Val,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: &'a Val,
    pub envelope: Envelope<'a>,
    /// Its place in its key's input log, from 1.
    pub position: u64,
}

/// One input a projection was given earlier, whose history a rewrite has
/// since changed: what it was, and what it is now. A row of its key's input
/// log the rewrite added, an input per route the key had or has.
#[derive(Debug)]
pub(crate) struct RewrittenVal<'a> {
    pub key: &'a str,
    /// The route it took, if named.
    pub route: Option<&'a str>,
    /// The instance (or the view key) the event came from.
    pub source: &'a StreamRef,
    /// Where the event was recorded, as the projection was given it.
    pub envelope: Envelope<'a>,
    /// What changed for this route: added to it, replaced on it, or removed from it.
    pub change: RewriteChange<'a, Val, Val>,
    /// The row's place in its key's input log, from 1: after every input the
    /// key was given before the rewrite.
    pub position: u64,
}

/// A projection as one run holds it: it is handed a key's inputs a run at a
/// time, each run of one kind (upstream's `projectionRuns`, Model.ts), each
/// input of the source at an index, and ends each run.
pub(crate) trait ProjectionHandler {
    /// The most rows of a key's input log it is handed at once: its batch.
    fn batch(&self) -> usize;

    /// Whether it follows the rewrites of the source at `source` (upstream's
    /// `rewrite` handler). A projection a rewrite of the model reaches
    /// through a source it does not follow refuses the run as it builds its
    /// handlers (upstream's `MissingRewriteHandler`).
    fn follows(&self, source: usize) -> bool;

    /// Handle a run of ordinary inputs, in order, then end the run.
    ///
    /// # Errors
    /// The host's fault, which halts the run.
    fn project(&mut self, run: &mut [Handed<InputVal<'_>>]) -> Handled;

    /// Follow a run of rewritten inputs, each of a source it follows, in
    /// order, then end the run.
    ///
    /// # Errors
    /// The host's fault, which halts the run.
    fn rewrite(&mut self, run: &mut [Handed<RewrittenVal<'_>>]) -> Handled;
}

/// One input of a run, of the source at `source`, with what its handler
/// writes for it.
pub(crate) struct Handed<I> {
    pub source: usize,
    pub input: I,
    pub writes: StreamWrites,
}

/// How a run went: `Ok(Err(stopped))` fails the story; `Err(fault)` is the
/// host's fault, which halts the run.
pub(crate) type Handled = Result<Result<(), Stopped>, Fault>;

/// Where a run stopped, with its defect: at the input at `input`, or at its
/// end (`None`).
pub(crate) struct Stopped {
    pub input: Option<usize>,
    pub defect: Defect,
}

/// Hand each input of a run to `handle`, in order, up to the first that dies.
pub(crate) fn each<I>(
    run: &mut [Handed<I>],
    mut handle: impl FnMut(&mut Handed<I>) -> Result<Result<(), Defect>, Fault>,
) -> Handled {
    for (at, handed) in run.iter_mut().enumerate() {
        if let Err(defect) = handle(handed)? {
            return Ok(Err(Stopped { input: Some(at), defect }));
        }
    }
    Ok(Ok(()))
}

/// Builds a projection's handler for one run, over the run's resources.
pub(crate) type BuildProjection =
    Rc<dyn Fn(&mut Resources) -> Result<Box<dyn ProjectionHandler>, Fault>>;

#[derive(Clone)]
pub(crate) struct ProjectionSourceSpec {
    pub(crate) origin: Origin,
    /// The Rust type of the source it was lowered from.
    pub(crate) ty: Option<TypeId>,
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
    pub(crate) fn new(origin: Origin) -> ProjectionSourceSpec {
        ProjectionSourceSpec { origin, ty: None, on: Tags::Any, keys: by_source_id() }
    }

    /// The events it consumes, by tag (upstream's projection `on`). Without
    /// it, every event: a rewrite of the source's events reaches the
    /// projection whatever they are.
    #[must_use]
    pub(crate) fn on<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> ProjectionSourceSpec {
        self.on = Tags::of(tags);
        self
    }

    /// The keys (and routes) an input goes to.
    #[must_use]
    pub(crate) fn keys(
        mut self,
        keys: impl Fn(&DeliveryVal<'_>) -> Result<Vec<To>, Fault> + 'static,
    ) -> ProjectionSourceSpec {
        self.keys = Rc::new(keys);
        self
    }
}

#[derive(Clone)]
pub(crate) struct ProjectionSpec {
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
    pub(crate) fn new(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<Box<dyn ProjectionHandler>, Fault> + 'static,
    ) -> ProjectionSpec {
        ProjectionSpec {
            name: name.into(),
            ty: None,
            sources: Vec::new(),
            writes: Vec::new(),
            build: Rc::new(build),
        }
    }
}

/// One entry of a stream key, as the runtime keeps it.
#[derive(Clone, Debug)]
pub(crate) struct EntryVal {
    pub event: Val,
    /// Its number on the key, from 1.
    pub seq: u64,
    /// When the input it was appended for was recorded.
    pub at: Timestamp,
}
