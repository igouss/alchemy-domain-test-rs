//! Aggregates and the commands they decide. An [`Aggregate`] is a thing
//! whose rules must hold in one transaction: it decides each [`Command`]
//! it lists ([`Handles`]) against its state, and its state is the fold of
//! the events it recorded ([`Envelope`] says where and when each was).
//! Its rules are [`Invariant`]s and [`Transition`]s; a [`Ref`] names one
//! instance, and [`Cx`] is what `decide` sees besides the state and the
//! command.

mod command;
pub(crate) mod list;

pub use command::{Command, CommandIdReused, Commit, Handles, Receipt, Refused};
pub(crate) use command::{command_specs, receipt};
pub use list::{CommandList, EachCommand};

use crate::dynamic::{AggregateSpec, Fault, Key, Name, ServiceKey, StreamRef, Val};
use crate::message::{Message, typed};
use crate::model::{ModelDef, Services};
use crate::runtime::Inner;
use crate::symbolic::{Int, Str};
use crate::telemetry::{self, ActiveSpan, AttributeValue, SpanContext};
use crate::time::Timestamp;
use crate::view::Source;
use std::any::{Any, TypeId};
use std::fmt;
use std::marker::PhantomData;

/// A thing whose rules must hold in one transaction. It decides commands
/// against its state, and its state is the fold of the events it recorded.
///
/// `State::default()` is the state of an instance that recorded nothing.
pub trait Aggregate: Sized + 'static {
    /// The aggregate's name: its streams are `NAME/id`.
    const NAME: &'static str;
    type State: Message + Default;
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

    /// What no command may do to the state.
    #[must_use]
    fn transitions() -> Vec<Transition<Self::State>> {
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
        Envelope {
            id,
            stream,
            seq,
            at,
            command_id,
            correlation_id,
        }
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

/// A rule every state of an aggregate keeps.
#[derive(Debug)]
pub struct Invariant<S> {
    pub name: &'static str,
    pub holds: fn(&S) -> bool,
}

impl<S> Invariant<S> {
    pub fn new(name: &'static str, holds: fn(&S) -> bool) -> Self {
        Invariant { name, holds }
    }
}

/// A rule every command keeps, from the state before it to the state after.
#[derive(Debug)]
pub struct Transition<S> {
    pub name: &'static str,
    pub holds: fn(&S, &S) -> bool,
}

impl<S> Transition<S> {
    pub fn new(name: &'static str, holds: fn(&S, &S) -> bool) -> Self {
        Transition { name, holds }
    }
}

/// One instance of an aggregate, or one key of a view's emitted events.
pub struct Ref<A> {
    id: String,
    aggregate: PhantomData<fn() -> A>,
}

impl<A: Source> Ref<A> {
    pub fn new(id: impl Into<String>) -> Self {
        Ref {
            id: id.into(),
            aggregate: PhantomData,
        }
    }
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
        Ref {
            id: self.id.clone(),
            aggregate: PhantomData,
        }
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
/// `DecideContext`, Aggregate.ts and Decision.ts).
pub struct Cx<'a> {
    now: Timestamp,
    command_id: Str,
    /// The instance's version before the command, for an aggregate's `decide`.
    version: Option<Int>,
    services: &'a Services,
    /// The decide span, when the run records one.
    span: Option<&'a ActiveSpan>,
}

impl fmt::Debug for Cx<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cx")
            .field("now", &self.now)
            .field("command_id", &self.command_id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl<'a> Cx<'a> {
    /// A context to call a decision's `decide` with outside a model, for
    /// the command sent under `command_id`: in a unit test of a handler, or
    /// a prover. Its annotations go nowhere. An aggregate's `decide` sees
    /// its instance's version too: give it with [`at_version`](Self::at_version).
    #[must_use]
    pub fn new(now: Timestamp, command_id: impl Into<Str>, services: &'a Services) -> Cx<'a> {
        Cx {
            now,
            command_id: command_id.into(),
            version: None,
            services,
            span: None,
        }
    }

    /// The same context, for the command at an aggregate's instance whose
    /// version before it is `version`.
    #[must_use]
    pub fn at_version(self, version: impl Into<Int>) -> Cx<'a> {
        Cx {
            version: Some(version.into()),
            ..self
        }
    }

    /// A context whose annotations go to the decide span `span`.
    pub(crate) fn traced(
        now: Timestamp,
        command_id: &str,
        services: &'a Services,
        span: Option<&'a ActiveSpan>,
    ) -> Cx<'a> {
        Cx {
            span,
            ..Cx::new(now, command_id, services)
        }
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

    /// A service the command's middleware (or a story's `provide`) provided.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.services.get::<T>()
    }

    /// A service provided under a key, whatever its type: how a host whose
    /// services are named at run time reads one.
    #[must_use]
    pub fn service(&self, key: &ServiceKey) -> Option<&'a dyn Any> {
        self.services.service(key)
    }

    /// Every service provided, with its key.
    pub fn services(&self) -> impl Iterator<Item = (&'a ServiceKey, &'a dyn Any)> {
        self.services.services()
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
        spec = spec.invariant(Name::of_static(rule.name), move |state: &Val| {
            Ok(holds(typed::<A::State>(state, "a state")?))
        });
    }
    for rule in A::transitions() {
        let holds = rule.holds;
        spec = spec.transition(
            Name::of_static(rule.name),
            move |before: &Val, after: &Val| {
                Ok(holds(
                    typed::<A::State>(before, "a state")?,
                    typed::<A::State>(after, "a state")?,
                ))
            },
        );
    }
    AggregateSpec {
        ty: Some(TypeId::of::<A>()),
        commands: command_specs::<A>(),
        ..spec
    }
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
