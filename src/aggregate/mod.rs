//! Aggregates and the commands they decide. An [`Aggregate`] is a thing
//! whose rules must hold in one transaction: it decides each [`Command`]
//! it lists ([`Handles`]) against its state, and its state is the fold of
//! the events it recorded ([`Envelope`] says where and when each was).
//! Its rules are [`Invariant`]s and [`Transition`]s, a transition over the
//! [`Step`] a command took; a [`Ref`] names one instance, and [`Cx`] is
//! what `decide` sees besides the state and the command.

mod command;
pub(crate) mod list;
pub(crate) mod rules;

pub use command::{Command, CommandIdReused, Commit, Handles, Receipt, Refused};
pub(crate) use command::{command_specs, receipt};
pub use list::{CommandList, EachCommand};
pub(crate) use rules::Taken;
pub use rules::{Invariant, Step, Transition};

use crate::block::Block;
use crate::block::{Name, StreamRef};
use crate::context::{Context, ContextKey};
#[cfg(feature = "wasm")]
use crate::dynamic::ServiceKey;
use crate::dynamic::{AggregateSpec, Fault, Key, StepVal, Val};
use crate::message::{Message, typed};
use crate::model::{ModelDef, Services, Written};
use crate::runtime::Inner;
use crate::symbolic::{Int, Str};
use crate::telemetry::{self, ActiveSpan, AttributeValue, SpanContext};
use crate::time::Timestamp;
use crate::view::Source;
#[cfg(feature = "wasm")]
use std::any::Any;
use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;

/// A thing whose rules must hold in one transaction. It decides commands
/// against its state, and its state is the fold of the events it recorded.
/// Its streams are named after it, as its [`Block`] names it (`Account/a-1`):
/// [`#[derive(Block)]`](macro@Block).
///
/// `State::default()` is the state of an instance that recorded nothing.
pub trait Aggregate: Block + Sized + 'static {
    /// The state commands are decided against: the fold of the events it recorded.
    type State: Message + Default;
    /// What it records when it accepts a command, and folds into its state.
    type Event: Message;
    /// The commands it decides, each one it implements [`Handles`] for:
    /// `(OpenAccount, DepositMoney, WithdrawMoney)`, one command alone, or
    /// `()` for an aggregate that only folds what decisions record on it
    /// (see [`CommandList`]). The model sends each to it, and a prover decides each.
    type Commands: CommandList<Self>;

    /// Apply an event to the state. Total: it never refuses, because
    /// `decide` already did. The envelope says where and when the event was
    /// committed (its `at` is the commit time, for state kept per day, say).
    fn evolve(state: Self::State, event: &Self::Event, envelope: &Envelope<'_>) -> Self::State;

    /// What no state may be. `Verify` looks for a sequence that breaks one;
    /// a story or a host told to enforce them (`enforce_invariants`) refuses
    /// every command whose events would break one.
    #[must_use]
    fn invariants() -> Vec<Invariant<Self::State>> {
        Vec::new()
    }

    /// What no command may do: each rule reads the [`Step`] a command took.
    /// `Verify` holds every step that records an event to them; a story
    /// never calls them.
    #[must_use]
    fn transitions() -> Vec<Transition<Self>> {
        Vec::new()
    }

    /// The instance with this id.
    fn at(id: impl Into<String>) -> Ref<Self> {
        Ref::new(id)
    }
}

/// What a committed event carries besides itself: upstream's `Envelope`
/// (Aggregate.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    /// The instance that committed it.
    pub id: &'a str,
    /// Its stream: `Aggregate/id`.
    pub stream: &'a str,
    /// Its number on the stream, from 1.
    pub seq: u64,
    at: Timestamp,
    /// The id of the command that recorded it.
    pub command_id: &'a str,
    /// The flow it belongs to: a story's command's own id, kept by every
    /// command a reaction to it sends, schedules or starts a saga run for.
    /// History (`given`) and a compaction's roll-up are flows of their own,
    /// named after their command id.
    pub correlation_id: &'a str,
}

impl<'a> Envelope<'a> {
    /// The envelope of the event number `seq` on an instance's stream,
    /// committed at `at` by a command in the flow `correlation_id`: to call
    /// `evolve` with outside a model, in a unit test or a prover.
    #[must_use]
    pub fn new(
        id: &'a str,
        stream: &'a str,
        seq: u64,
        at: Timestamp,
        command_id: &'a str,
        correlation_id: &'a str,
    ) -> Self {
        Envelope { id, stream, seq, at, command_id, correlation_id }
    }

    /// When it was committed: the story's clock for history (`given`) too.
    /// In a proof, the time the command is handled at, any time.
    #[must_use]
    pub fn at(&self) -> Timestamp {
        self.at
    }
}

/// An [`Envelope`] that owns what it says: for what outlives the event's
/// delivery, as a policy's trigger does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvelopeBuf {
    id: String,
    stream: String,
    seq: u64,
    at: Timestamp,
    command_id: String,
    correlation_id: String,
}

impl EnvelopeBuf {
    /// The envelope it holds.
    #[must_use]
    pub fn envelope(&self) -> Envelope<'_> {
        Envelope::new(
            &self.id,
            &self.stream,
            self.seq,
            self.at,
            &self.command_id,
            &self.correlation_id,
        )
    }
}

impl From<&Envelope<'_>> for EnvelopeBuf {
    fn from(envelope: &Envelope<'_>) -> EnvelopeBuf {
        EnvelopeBuf {
            id: envelope.id.to_string(),
            stream: envelope.stream.to_string(),
            seq: envelope.seq,
            at: envelope.at,
            command_id: envelope.command_id.to_string(),
            correlation_id: envelope.correlation_id.to_string(),
        }
    }
}

/// One instance of an aggregate, or one key of a view's emitted events.
pub struct Ref<A> {
    id: String,
    aggregate: PhantomData<fn() -> A>,
}

impl<A: Source> Ref<A> {
    /// The instance with id `id` (for a view, the key `id`): its stream is `Aggregate/id`.
    pub fn new(id: impl Into<String>) -> Self {
        Ref { id: id.into(), aggregate: PhantomData }
    }
    /// Its id within its aggregate: `a-1` of `Account/a-1`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The instance's stream: `Aggregate/id` (`View/key` for a view's emitted events).
    #[must_use]
    pub fn stream(&self) -> StreamRef {
        StreamRef::new(A::origin(), self.id.clone())
    }
}

impl<A> Clone for Ref<A> {
    fn clone(&self) -> Self {
        Ref { id: self.id.clone(), aggregate: PhantomData }
    }
}
impl<A: Source> fmt::Debug for Ref<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.stream(), f)
    }
}
impl<A> PartialEq for Ref<A> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// What a `decide` sees besides the state and the command (upstream's
/// `DecideContext`, Aggregate.ts and Decision.ts): the clock, how the
/// command was sent, and the request contexts `X` it declares
/// ([`Command::Context`]), as [`context`](Self::context) reads them.
pub struct Cx<'a, X: Context = ()> {
    now: Timestamp,
    command_id: Str,
    /// The instance's version before the command, for an aggregate's `decide`.
    version: Option<Int>,
    services: &'a Services,
    context: X::Ref<'a>,
    /// The decide span, when the run records one.
    span: Option<&'a ActiveSpan>,
}

impl<X: Context> fmt::Debug for Cx<'_, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cx")
            .field("now", &self.now)
            .field("command_id", &self.command_id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl<'a> Cx<'a> {
    /// A context to call `decide` with outside a model, for the command
    /// sent under `command_id` with `services`: in a unit test of a handler,
    /// or a prover. Its annotations go nowhere. A command that declares
    /// request contexts reads them from `services` once it is
    /// [`declaring`](Self::declaring) them; an aggregate's `decide` sees its
    /// instance's version too: give it with [`at_version`](Self::at_version).
    #[must_use]
    pub fn new(now: Timestamp, command_id: impl Into<Str>, services: &'a Services) -> Cx<'a> {
        Cx { now, command_id: command_id.into(), version: None, services, context: (), span: None }
    }

    /// A context whose annotations go to the decide span `span`.
    pub(crate) fn traced(
        now: Timestamp,
        command_id: &str,
        services: &'a Services,
        span: Option<&'a ActiveSpan>,
    ) -> Cx<'a> {
        Cx { span, ..Cx::new(now, command_id, services) }
    }
}

impl<'a, X: Context> Cx<'a, X> {
    /// The same context, for the command at an aggregate's instance whose
    /// version before it is `version`.
    #[must_use]
    pub fn at_version(self, version: impl Into<Int>) -> Cx<'a, X> {
        Cx { version: Some(version.into()), ..self }
    }

    /// The same context, for a command that declares the request contexts
    /// `Y`.
    ///
    /// # Errors
    /// The first of `Y` the services lack.
    pub fn declaring<Y: Context>(&self) -> Result<Cx<'a, Y>, ContextKey> {
        Ok(self.with_context(Y::read(self.services)?))
    }

    /// The same context, for a command that declares the request contexts
    /// `Y`, sent with `context`: how a unit test of a handler, or a
    /// prover, gives `decide` what it reads with [`context`](Self::context).
    #[must_use]
    pub fn with_context<Y: Context>(&self, context: Y::Ref<'a>) -> Cx<'a, Y> {
        Cx {
            now: self.now,
            command_id: self.command_id.clone(),
            version: self.version,
            services: self.services,
            context,
            span: self.span,
        }
    }

    /// The request contexts the command declares, as it was sent with them:
    /// `&CurrentActor` for one, a tuple of references for several.
    #[must_use]
    pub fn context(&self) -> X::Ref<'a> {
        self.context
    }

    /// The id the command was sent under; its events' envelopes carry it
    /// too. A command sent again under it is answered its first receipt,
    /// and is not decided again. In a proof, any id.
    #[must_use]
    pub fn command_id(&self) -> &Str {
        &self.command_id
    }

    /// For an aggregate's `decide`: its instance's version before the
    /// command, how many events it holds (`0` for a new instance). In a
    /// proof, any version. A decision's `decide` has none (`None`): it
    /// reads each instance's version from its slot.
    #[must_use]
    pub fn version(&self) -> Option<Int> {
        self.version
    }

    /// Annotate the command's decide span (upstream's `annotateCurrentSpan`):
    /// set `key` to `value`, replacing what the key held. Nothing is
    /// recorded, and `value` is never read, unless a tracer records the
    /// span: so a proof, whose values are symbolic, never reads one.
    pub fn annotate(&self, key: &str, value: impl Into<AttributeValue>) {
        telemetry::annotate(self.span, key, value);
    }

    /// The decide span, when a tracer records it: what a handler passes on
    /// to correlate its own work.
    #[must_use]
    pub fn span(&self) -> Option<&SpanContext> {
        self.span.map(ActiveSpan::context)
    }

    /// The time the command is stamped with. In a proof, any time.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.now
    }

    /// The service provided under `name`, whatever its type: how a host
    /// whose services are named at run time reads one.
    #[must_use]
    #[cfg(feature = "wasm")]
    pub(crate) fn named(&self, name: &Name) -> Option<&'a dyn Any> {
        self.services.service(&ServiceKey::Named(name.clone()))
    }
}

/// An aggregate, lowered: its initial state, its fold, its rules and the
/// commands it decides.
pub(crate) fn aggregate_spec<A: Aggregate>() -> AggregateSpec {
    let mut spec = AggregateSpec::new(
        Name::of_static(A::NAME),
        Val::new(A::State::default()),
        |state: &mut Val, event: &Val, envelope: &Envelope<'_>| {
            let event = typed::<A::Event>(event, "an event")?;
            let state = state.make_mut::<A::State>().ok_or_else(|| {
                Fault::new(format!("an instance of {} holds another state", A::NAME))
            })?;
            *state = A::evolve(std::mem::take(state), event, envelope);
            Ok(())
        },
    );
    for rule in A::invariants() {
        let holds = rule.holds;
        let written = Written::new(rule.source, move |state: &Val| {
            Ok(holds(typed::<A::State>(state, "a state")?))
        });
        spec = spec.invariant(Name::of_static(rule.name), written);
    }
    for rule in A::transitions() {
        let holds = rule.holds;
        let written = Written::new(rule.source, move |step: &StepVal<'_, Val>| {
            let events = (step.events.iter())
                .map(|event| typed::<A::Event>(event, "an event").cloned())
                .collect::<Result<Vec<_>, _>>()?;
            let taken =
                Taken { command: step.command.as_any(), events: &events, services: step.services };
            Ok(holds(&Step::new(
                typed::<A::State>(step.before, "a state")?,
                typed::<A::State>(step.after, "a state")?,
                &taken,
            )))
        });
        spec = spec.transition(Name::of_static(rule.name), written);
    }
    AggregateSpec { ty: Some(TypeId::of::<A>()), commands: command_specs::<A>(), ..spec }
}

/// One instance's state, as `A`'s: the initial state when it recorded
/// nothing, or when the model's aggregate of `A`'s name is not `A`.
pub(crate) fn state_of<A: Aggregate>(
    model: &ModelDef,
    inner: &Inner,
    instance: &Ref<A>,
) -> A::State {
    model
        .aggregate_of(&Key::of::<A>(A::NAME))
        .ok()
        .and_then(|aggregate| {
            inner
                .instance(aggregate, instance.id())
                .and_then(|found| found.state.downcast_ref::<A::State>().cloned())
        })
        .unwrap_or_default()
}
