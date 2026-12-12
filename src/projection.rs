//! Projections and streams: what a model hands outside itself. A projection
//! consumes events into a store it owns (a table, an index, a [`Stream`]),
//! one input at a time, in order per key, and never sends commands: replaying
//! it must never act on the world again. A stream is a keyed, append-only log
//! a projection writes and clients read.
//!
//! Ported from upstream's Projection.ts and Stream.ts, run as InMemory.ts
//! runs them in a story: a projection is a read, which orders nothing.

use crate::aggregate::{Envelope, Ref};
use crate::context::Context;
use crate::definition::DefinitionProblem;
use crate::dynamic::{
    DeliveryVal, EntryVal, Fault, InputVal, Name, ProjectionHandler, ProjectionSourceSpec,
    ProjectionSpec, Rewriter, RewrittenVal, StreamSpec, Val,
};
use crate::message::{Defect, Message, Variants, typed};
use crate::resources::Resources;
use crate::runtime::DeliveryId;
use crate::time::Timestamp;
use crate::view::{Source, To, parts};
use std::any::TypeId;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

/// Declares a [`Stream`](trait@Stream) as `#[stream(..)]` says: its
/// `event`; the `context` and `rejection` that guard its reads, `()` and
/// [`Never`](crate::message::Never) unless it says; and its `name`, the
/// type's unless it says.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::{CardEvent, CurrentActor, NotOwner};
/// #[derive(Debug, Stream)]
/// #[stream(event = CardEvent, context = CurrentActor, rejection = NotOwner)]
/// struct AccountCard;
///
/// assert_eq!(AccountCard::NAME, "AccountCard");
/// ```
///
/// It declares its events:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Debug, Stream)]
/// #[stream(name = "Cards")]
/// struct AccountCard;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Stream;

/// Consumes events into a store it owns: a database, a search index, or a
/// [`Stream`]. It holds its store (as a policy holds its ports), lists its
/// sources and the streams it writes in [`sources`](Self::sources), and
/// implements [`Projects`] for each source.
///
/// Inputs are routed to keys and handled one at a time, in order per key.
/// Upstream runs a projection at least once per input, so its writes should
/// be idempotent (an upsert keyed by the envelope's stream and `seq` is). A
/// story hands each input over exactly once. Each run of the model (each order
/// a story explores) builds its own projection with the model's factory, so a
/// store taken from the run's [`Resources`] is that run's.
///
/// History (a story's `given`) reaches projections, as it reaches views.
pub trait Projection: Sized + 'static {
    const NAME: &'static str;

    /// The sources it consumes, each one it implements [`Projects`] for, and
    /// the streams it writes: `sources.from::<Wallet>().writes::<WalletCard>()`.
    /// Read once, as the model is declared: what a projection consumes is a
    /// fact of its type, not of a value.
    fn sources(sources: &mut ProjectionSources<Self>);
}

/// How a projection consumes one source's events.
pub trait Projects<S: Source>: Projection {
    /// The variants of the source's events it consumes (upstream's `on`):
    /// every one, unless said otherwise:
    /// `const ON: Variants<AccountEvent> = variants![AccountEvent::Opened];`.
    /// A rewrite reaches it only through these.
    const ON: Variants<S::Event> = Variants::ALL;

    /// The keys (and routes) an input goes to, given the source's state after
    /// the event (a view's, or `()` for an aggregate): the source's id, unless
    /// said otherwise. Routes to one key share the key's position.
    fn keys(source: &Ref<S>, _event: &S::Event, _state: &S::State) -> Vec<To> {
        vec![To::key(source.id())]
    }

    /// Handle one input: write it to the store, append to the streams the
    /// projection writes (`writes.append(WalletCard, ..)`), or replace
    /// what it appended for the input (`writes.replace(WalletCard, ..)`).
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`.
    fn project(&self, input: &Input<'_, S>, writes: &mut StreamWrites) -> Result<(), Defect>;
}

/// How a projection follows a rewrite of one source's events: upstream's
/// `rewrite` handler. A projection given events that a rewrite in the model
/// changes needs one, listed with `sources.from::<S>().rewrites::<S>()`: a
/// rewrite that changes an input it was given fails the story without it.
pub trait Rewrites<S: Source>: Projects<S> {
    /// Follow one input the projection was given earlier, which a rewrite
    /// has since changed (its event, the state of the view it came from, or
    /// its routes to this key) or removed: overwrite a row, remove it, adjust
    /// a total, or keep it. Replace what was appended to a stream for the
    /// input with `writes.replace(WalletCard, ..)` (no events removes them),
    /// or append more for it with `writes.append(WalletCard, ..)`. Each is a
    /// new row of the key's input log, an input per route the key had or has.
    /// (An event a rewrite newly gives this key is an ordinary input, for
    /// `project`, as upstream's InMemory.ts `reviseIntake` takes it.)
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`.
    fn rewrite(&self, input: &Rewritten<'_, S>, writes: &mut StreamWrites) -> Result<(), Defect>;
}

/// One input a projection was given earlier, whose history has since been
/// rewritten: what it was, and what it is now (upstream's `Projection.Rewritten`).
#[derive(Debug)]
pub struct Rewritten<'a, S: Source> {
    /// The key the input was routed to.
    pub key: &'a str,
    /// The route named in `keys` it took, if any.
    pub route: Option<&'a str>,
    /// The aggregate instance (or the view key) the event came from.
    pub source: &'a Ref<S>,
    /// Where the event was recorded, as the projection was given it.
    pub envelope: Envelope<'a>,
    /// The event as the projection was given it; `None` when the key was not
    /// given it on this route before: the rewrite moved it to this route.
    pub before: Option<&'a S::Event>,
    /// The event as it is now; `None` when the key is no longer given it on
    /// this route.
    pub after: Option<&'a S::Event>,
    /// The source's state after the event as it is now: the view's, or `()`.
    /// `None` when the event is gone.
    pub state: Option<&'a S::State>,
    /// The row's place in its key's input log, from 1: after every input the
    /// key was given before the rewrite (routes share it).
    pub position: u64,
}

/// One input a projection handles: an event, the key it was routed to, and
/// where it came from (upstream's `Projection.Input`).
#[derive(Debug)]
pub struct Input<'a, S: Source> {
    /// The key the input was routed to.
    pub key: &'a str,
    /// The route named in `keys` that brought it here, if any.
    pub route: Option<&'a str>,
    /// The aggregate instance (or the view key) the event came from.
    pub source: &'a Ref<S>,
    pub event: &'a S::Event,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: &'a S::State,
    /// Where the event was recorded: the source's stream (`View/key` for a
    /// view's event), its number there, the commit time and the command id.
    pub envelope: Envelope<'a>,
    /// The input's place in its key's input log, from 1.
    pub position: u64,
}

/// A keyed, append-only log: one ordered list of entries per key. A
/// projection writes it (the one that lists it in its `writes`), and it is
/// read by its key: its latest entry is its current value.
///
/// [`#[derive(Stream)]`](macro@Stream) declares it from what differs from
/// the defaults; an impl by hand says every item.
pub trait Stream: 'static {
    const NAME: &'static str;
    /// The events its entries may be.
    type Event: Message;
    /// The request contexts a client's read of it is sent with, which its
    /// validator reads (upstream's `middleware`): `()` for none.
    type Context: Context;
    /// What its validator refuses a client's read with (upstream's
    /// `rejects`): [`Never`](crate::message::Never) for none. A stream that
    /// declares a context or a rejection guards its reads: a model takes it
    /// with its validator ([`ModelBuilder::guarded_stream`](crate::model::ModelBuilder::guarded_stream)).
    type Rejection: Message;
}

/// One entry of a stream key: the event appended, and where it sits.
pub struct Entry<St: Stream> {
    pub event: St::Event,
    /// Its number on the key, from 1.
    pub seq: u64,
    /// When the input it was appended for was recorded.
    pub at: Timestamp,
}

impl<St: Stream> Clone for Entry<St> {
    fn clone(&self) -> Self {
        Entry { event: self.event.clone(), seq: self.seq, at: self.at }
    }
}
impl<St: Stream> fmt::Debug for Entry<St> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("event", &self.event)
            .field("seq", &self.seq)
            .field("at", &self.at)
            .finish()
    }
}
impl<St: Stream> PartialEq for Entry<St> {
    fn eq(&self, other: &Self) -> bool {
        self.event == other.event && self.seq == other.seq && self.at == other.at
    }
}

/// A typed stream as a model lists it: its name, and its type. A model
/// lists one type per name, and the runtime writes a stream only for a
/// projection that lists that type in its `writes`.
pub(crate) fn stream_spec<St: Stream>() -> StreamSpec {
    StreamSpec { ty: Some(TypeId::of::<St>()), ..StreamSpec::new(St::NAME) }
}

/// Every key of every stream.
pub(crate) type EntryLog = BTreeMap<(Name, String), Vec<EntryVal>>;

/// What the runtime keeps of each stream key besides its entries: the last
/// `seq` given out, and the input each entry was appended for.
#[derive(Default)]
pub(crate) struct KeyMeta {
    pub top: u64,
    pub from: Vec<Rc<DeliveryId>>,
}

pub(crate) type EntryMeta = BTreeMap<(Name, String), KeyMeta>;

/// One write to a stream, until the runtime applies it to the input's key.
pub(crate) enum Write {
    /// An entry appended for the input.
    Append { stream: StreamSpec, event: Val },
    /// The events that take the place of the entries appended for the input.
    Replace { stream: StreamSpec, events: Vec<Val> },
}

/// What a projection's handler writes to the streams it lists in its
/// `writes`, on the key of the input it handles (upstream's `Stream.append`
/// and `Stream.rewrite`, Stream.ts): either handler may do either, as
/// upstream's may. The runtime applies them in order once the handler is
/// done; a write to a stream the projection does not list in its `writes`
/// fails the story.
#[derive(Default)]
pub struct StreamWrites {
    pub(crate) pending: Vec<Write>,
}

impl fmt::Debug for StreamWrites {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamWrites").finish_non_exhaustive()
    }
}

impl StreamWrites {
    /// Append an entry to a stream, for the input being handled. In a
    /// `rewrite` handler it comes after every entry the key has, appended
    /// for the input rewritten.
    pub fn append<St: Stream>(&mut self, _: St, event: St::Event) -> &mut Self {
        self.append_to(&stream_spec::<St>(), Val::new(event))
    }

    /// [`append`](Self::append), to a stream as a model defined at run time names it.
    pub fn append_to(&mut self, stream: &StreamSpec, event: Val) -> &mut Self {
        self.pending.push(Write::Append { stream: stream.clone(), event });
        self
    }

    /// Replace what was appended to a stream for the input being handled
    /// (upstream's `Stream.rewrite`; `reviseEntries`, Platform.ts): each
    /// entry takes the next of `events` and keeps its `seq`, an entry with no
    /// event left is removed, and an event with no entry left is appended. No
    /// events removes every entry appended for the input. In a `rewrite`
    /// handler, for the input rewritten; in a `project` handler, for the
    /// input being handled: what it appended before, routes included.
    pub fn replace<St: Stream>(
        &mut self,
        _: St,
        events: impl IntoIterator<Item = St::Event>,
    ) -> &mut Self {
        self.replace_in(&stream_spec::<St>(), events.into_iter().map(Val::new).collect())
    }

    /// [`replace`](Self::replace), on a stream as a model defined at run time names it.
    pub fn replace_in(&mut self, stream: &StreamSpec, events: Vec<Val>) -> &mut Self {
        self.pending.push(Write::Replace { stream: stream.clone(), events });
        self
    }

    /// How many writes are waiting to be applied.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// Nothing is waiting to be applied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// A stream key's entries, as `St`'s: only the model's stream of `St`'s
/// name, of `St`'s type, is written under it.
pub(crate) fn entries_of<St: Stream>(log: &[EntryVal]) -> Vec<Entry<St>> {
    log.iter()
        .filter_map(|entry| {
            Some(Entry {
                event: entry.event.downcast_ref::<St::Event>()?.clone(),
                seq: entry.seq,
                at: entry.at,
            })
        })
        .collect()
}

/// How a projection of type `P` handles the inputs of one of its sources,
/// and follows the source's rewrites if it does.
struct ProjectOn<P> {
    project: ProjectFn<P>,
    rewrite: Option<RewriteFn<P>>,
}

/// How a projection of type `P` handles one input of a source.
type ProjectFn<P> = fn(&P, &InputVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

/// How a projection of type `P` follows one rewritten input of a source.
type RewriteFn<P> = fn(&P, &RewrittenVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

/// A projection as one run holds it: its instance (and the store it owns),
/// and how it handles each source it lists.
struct BoundProjection<P> {
    projection: P,
    on: Rc<[ProjectOn<P>]>,
}

impl<P: Projection> ProjectionHandler for BoundProjection<P> {
    fn project(
        &self,
        source: usize,
        input: &InputVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        Ok((self.on[source].project)(&self.projection, input, writes))
    }

    fn rewriter(&self, source: usize) -> Option<Rewriter<'_>> {
        let rewrite = self.on[source].rewrite?;
        Some(Box::new(move |input, writes| Ok(rewrite(&self.projection, input, writes))))
    }
}

/// Hand a projection one input of `S`.
fn project_on<P: Projects<S>, S: Source>(
    projection: &P,
    input: &InputVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let (event, state) =
        parts::<S>(input.event, input.state).map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Input {
        key: input.key,
        route: input.route,
        source: &source,
        event,
        state,
        envelope: input.envelope,
        position: input.position,
    };
    projection.project(&input, writes)
}

/// Hand a projection's `rewrite` handler one input of `S` a rewrite changed.
fn rewrite_on<P: Rewrites<S>, S: Source>(
    projection: &P,
    input: &RewrittenVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let taken = || -> Result<_, Fault> {
        Ok((
            input.before.map(|event| typed::<S::Event>(event, "an event")).transpose()?,
            input.after.map(|event| typed::<S::Event>(event, "an event")).transpose()?,
            input.state.map(|state| typed::<S::State>(state, "a source's state")).transpose()?,
        ))
    };
    let (before, after, state) = taken().map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Rewritten {
        key: input.key,
        route: input.route,
        source: &source,
        envelope: input.envelope,
        before,
        after,
        state,
        position: input.position,
    };
    projection.rewrite(&input, writes)
}

/// The sources a projection consumes and the streams it writes, as its
/// [`Projection::sources`] lists them.
pub struct ProjectionSources<P: Projection> {
    name: Name,
    sources: Vec<ProjectionSourceSpec>,
    on: Vec<ProjectOn<P>>,
    writes: Vec<StreamSpec>,
    problems: Vec<DefinitionProblem>,
}

impl<P: Projection> std::fmt::Debug for ProjectionSources<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionSources")
            .field("name", &self.name)
            .field("sources", &self.sources)
            .field("problems", &self.problems)
            .finish_non_exhaustive()
    }
}

impl<P: Projection> ProjectionSources<P> {
    /// A source it consumes: an aggregate, or a view's emitted events.
    pub fn from<S: Source>(&mut self) -> &mut Self
    where
        P: Projects<S>,
    {
        let mut spec =
            ProjectionSourceSpec::new(S::origin()).keys(|delivered: &DeliveryVal<'_>| {
                let (event, state) = parts::<S>(delivered.event, delivered.state)?;
                let source = Ref::new(delivered.source.key());
                Ok(<P as Projects<S>>::keys(&source, event, state))
            });
        if let Some(tags) = <P as Projects<S>>::ON.tags() {
            spec = spec.on(tags);
        }
        self.sources.push(ProjectionSourceSpec { ty: Some(S::block_type()), ..spec });
        self.on.push(ProjectOn { project: project_on::<P, S>, rewrite: None });
        self
    }

    /// A source it consumes whose rewrites it follows (upstream's `rewrite`
    /// handler): list it with `from` first. A projection given events a
    /// rewrite changes needs this, or the rewrite fails the story.
    pub fn rewrites<S: Source>(&mut self) -> &mut Self
    where
        P: Rewrites<S>,
    {
        let origin = S::origin();
        let Some(at) = self.sources.iter().position(|s| s.origin == origin) else {
            self.problems.push(DefinitionProblem::FollowsUnconsumed {
                projection: self.name.clone(),
                origin,
            });
            return self;
        };
        self.on[at].rewrite = Some(rewrite_on::<P, S>);
        self
    }

    /// A stream it writes. Each stream has exactly one writer.
    pub fn writes<St: Stream>(&mut self) -> &mut Self {
        let stream = stream_spec::<St>();
        if !self.writes.contains(&stream) {
            self.writes.push(stream);
        }
        self
    }
}

/// A projection each run builds afresh with `make`, lowered: its spec, and
/// the problems in the list of its sources.
pub(crate) fn projection_spec<P: Projection>(
    make: impl Fn(&mut Resources) -> P + 'static,
) -> (ProjectionSpec, Vec<DefinitionProblem>) {
    let name = Name::of_static(P::NAME);
    let mut sources = ProjectionSources {
        name: name.clone(),
        sources: Vec::new(),
        on: Vec::new(),
        writes: Vec::new(),
        problems: Vec::new(),
    };
    P::sources(&mut sources);
    let on: Rc<[ProjectOn<P>]> = sources.on.into();
    let projection = ProjectionSpec {
        ty: Some(TypeId::of::<P>()),
        sources: sources.sources,
        writes: sources.writes,
        ..ProjectionSpec::new(name, move |resources| {
            let handler: Rc<dyn ProjectionHandler> =
                Rc::new(BoundProjection { projection: make(resources), on: on.clone() });
            Ok(handler)
        })
    };
    (projection, sources.problems)
}
