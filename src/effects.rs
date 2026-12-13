//! What a policy or a saga does through the [`Effects`] it is given, beside
//! sending commands and calling external systems: schedule a command for
//! later ([`Due`]), and wait on several effects at once ([`all`], [`join`],
//! [`race`]).
//!
//! # Examples
//!
//! A deadline a policy arms when a transfer needs approval, under an id that
//! names it; and the waits on several futures, here plain ones:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use bank_domain::{ExpireTransfer, Transfer, TransferEvent};
//! use alchemy_domain_test::effects::{Due, ScheduleReceipt, UnscheduleError, all, join, race};
//! use alchemy_domain_test::host::{Host, HostError, block_on};
//! use std::time::Duration;
//!
//! #[derive(Debug, Policy)]
//! #[policy(sources(Transfer))]
//! struct ApprovalDeadline;
//!
//! impl Reacts<Transfer> for ApprovalDeadline {
//!     fn reacts_to(event: &TransferEvent) -> bool {
//!         matches!(event, TransferEvent::Requested { needs_approval: true, .. })
//!     }
//!
//!     async fn react(&self, cx: Effects, trigger: Trigger<Transfer>) {
//!         let id = trigger.source.id();
//!         let due = Due::after(Duration::from_hours(24)).id(format!("expire:{id}"));
//!         cx.schedule(ExpireTransfer { transfer_id: id.into() }, due).await;
//!     }
//! }
//!
//! let bank = Model::builder("Bank").aggregate(Transfer).policy(|_| ApprovalDeadline).build()?;
//!
//! // An embedder schedules and cancels through a host: cancelled again, it says why not.
//! let host = Host::builder(bank).build()?;
//! let (t1, expire) = (Transfer::at("t-1"), ExpireTransfer { transfer_id: "t-1".into() });
//! let due = Due::after(Duration::from_hours(24)).id("expire:t-1");
//! let receipt: ScheduleReceipt = host.schedule(expire, due)?;
//! host.unschedule(&t1, &receipt.command_id)?;
//! let again = host.unschedule(&t1, &receipt.command_id);
//! assert!(matches!(again, Err(HostError::Unscheduled(UnscheduleError::AlreadyCancelled { .. }))));
//!
//! assert_eq!(block_on(all([1, 2, 3].map(|n| async move { n * 2 }))), [2, 4, 6]);
//! assert_eq!(block_on(join(async { 1 }, async { "one" })), (1, "one"));
//! assert_eq!(block_on(race([1, 2].map(|n| async move { n }))), 1);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub use crate::concurrent::{all, join, race};

use crate::Aggregate;
use crate::Block;
use crate::Command;
use crate::Defect;
use crate::Effects;
use crate::Timestamp;
use crate::View;
use crate::aggregate::Ref;
use crate::aggregate::state_of;
use crate::aggregate::{Receipt, Refused, receipt};
use crate::block::{Name, StreamRef};
use crate::dynamic::{Key, Val};
use crate::message::typed;
use crate::rewrite::{
    CompactReceipt, Compaction, CompactionLossy, InvariantBroken, Rewrite, RewriteOptions,
    RewriteReceipt,
};
use crate::runtime::{Resource, die, hold_turn, interrupt};
use crate::saga::{Operation, Run, Saga, Signal, operation_ref};
use crate::stream::{Entry, Stream};
use std::fmt;
use std::time::Duration;

impl Effects {
    /// These effects, with a service provided to the commands sent through
    /// them: what a command's middleware would provide for a caller. A saga
    /// run they start is given none of it (see [`Executes`](crate::saga::Executes)).
    #[must_use]
    pub fn with<T: 'static>(&self, service: T) -> Effects {
        self.serving(self.services().clone().with(service))
    }

    /// Send a command.
    ///
    /// # Errors
    /// The rejection the command was refused with.
    pub async fn send<C: Command>(&self, command: C) -> Result<Receipt<C::Reply>, C::Rejection> {
        let decided = self.send_keyed(&Key::of::<C>(), Val::new(command)).await;
        match receipt::<C>(decided) {
            Ok(outcome) => outcome,
            Err(defect) => die(self.runtime(), defect).await,
        }
    }

    /// [`send`](Self::send), under an id of the caller's (upstream's
    /// `send(command, { commandId })`): sent again under it, it is answered
    /// its first receipt, with its events as they are now, and decided no
    /// more; another command under it is not applied. See [`Refused`'s
    /// example](crate::aggregate::Refused#examples).
    ///
    /// # Errors
    /// Its rejection, or [`Refused::CommandIdReused`].
    pub async fn send_as<C: Command>(
        &self,
        command_id: impl Into<String>,
        command: C,
    ) -> Result<Receipt<C::Reply>, Refused<C::Rejection>> {
        let decided = self
            .send_keyed_as(&Key::of::<C>(), Val::new(command), &command_id.into())
            .await
            .map_err(Refused::CommandIdReused)?;
        match receipt::<C>(decided) {
            Ok(outcome) => outcome.map_err(Refused::Rejected),
            Err(defect) => die(self.runtime(), defect).await,
        }
    }

    /// Send a command later: at a time, or after a while on the clock
    /// (`Duration` or `Timestamp`), optionally under an id of the caller's
    /// (`Due::after(d).id("expire:h-1")`). Scheduling under an id the instance
    /// already has replaces that command, pending or already run, so a deadline
    /// can be armed again. Without an id the command gets one derived as a
    /// send's, so two schedules never replace each other. The receipt has the
    /// id to [`unschedule`](Self::unschedule) it by, and when it is due.
    ///
    /// Only an aggregate's command is scheduled: one a decision decides, or
    /// one nothing in the model decides, ends the task with a defect, as
    /// upstream's decision client dies.
    ///
    /// A command scheduled this way should never be refused: nobody waits to
    /// handle the rejection when it fires (it is dropped).
    pub async fn schedule<C: Command>(&self, command: C, due: impl Into<Due>) -> ScheduleReceipt {
        self.schedule_keyed(&Key::of::<C>(), Val::new(command), due.into()).await
    }

    /// Cancel a pending scheduled command by the id it was scheduled under
    /// (the one its receipt has). Once this succeeds the command never runs.
    ///
    /// # Errors
    /// It ran first, it was cancelled before, or nothing was scheduled under the id.
    pub fn unschedule<A: Aggregate>(
        &self,
        instance: &Ref<A>,
        id: &str,
    ) -> Result<(), UnscheduleError> {
        self.unschedule_on(&instance.stream(), id)
    }

    /// Run a rewrite on one instance (upstream's `client.rewrite`). It
    /// returns once the instance and every view and projection built from it
    /// are rewritten: what upstream's `rewritten` waits for has happened.
    /// The model must list it; a projection it reaches with no rewrite
    /// handler fails the story.
    ///
    /// # Errors
    /// [`InvariantBroken`] when the state it would leave breaks one of the
    /// aggregate's invariants: nothing changed.
    pub async fn rewrite<R: Rewrite>(
        &self,
        instance: &Ref<R::Aggregate>,
        rewrite: R,
    ) -> Result<RewriteReceipt, InvariantBroken> {
        self.rewrite_with(instance, rewrite, RewriteOptions::default()).await
    }

    /// [`rewrite`](Self::rewrite), with its options: the id it runs under
    /// (by default this task's next, so a saga step that runs again
    /// rewrites once).
    ///
    /// # Errors
    /// [`InvariantBroken`], as [`rewrite`](Self::rewrite).
    pub async fn rewrite_with<R: Rewrite>(
        &self,
        instance: &Ref<R::Aggregate>,
        rewrite: R,
        options: RewriteOptions,
    ) -> Result<RewriteReceipt, InvariantBroken> {
        self.rewrite_val(
            <R::Aggregate as Block>::NAME,
            &Key::of::<R>(),
            instance.id(),
            &Val::new(rewrite),
            options,
        )
        .await
    }

    /// Compact one instance now (upstream's `client.compact`) with the
    /// model's compaction `C`: commit its roll-up, archive what it replaces
    /// and remove it. The run's own implementation of `C`, which the model
    /// built, archives.
    ///
    /// # Errors
    /// [`CompactionLossy`] when folding the roll-up does not give the state
    /// back: nothing changed.
    pub async fn compact<C: Compaction>(
        &self,
        instance: &Ref<C::Aggregate>,
        _: C,
    ) -> Result<CompactReceipt, CompactionLossy> {
        self.compact_val(<C::Aggregate as Block>::NAME, &Key::of::<C>(), instance.id()).await
    }

    /// An aggregate instance's state now. An aggregate the model does not
    /// hold under `A`'s name and type ends the task with a defect.
    pub async fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        self.held(self.model().aggregate_of(&Key::of::<A>())).await;
        state_of(self.model(), &self.reading(Resource::Stream(instance.stream())), instance)
    }

    /// One key of a view now, if any event reached it. A view the model
    /// does not hold under `V`'s name and type ends the task with a defect.
    pub async fn view<V: View>(&self, _: V, key: &str) -> Option<V::State> {
        self.held(self.model().view_of(&Key::of::<V>())).await;
        let inner = self.reading(Resource::Stream(StreamRef::view(V::NAME, key)));
        inner.view_state::<V>(key).cloned()
    }

    /// Every entry appended to a stream key so far, in order: its latest is
    /// the key's current value, every batch the projections hold handed over
    /// first. A stream the model does not hold under `St`'s name and type
    /// ends the task with a defect.
    pub async fn entries<St: Stream>(&self, _: St, key: &str) -> Vec<Entry<St>> {
        self.held(self.model().stream_of(&Key::of::<St>())).await;
        let rt = self.runtime();
        rt.state_mut().hand_over(&rt.setup);
        let stream = Name::of_static(St::NAME);
        self.reading(Resource::Entries { stream, key: key.to_string() }).entries_at::<St>(key)
    }

    /// Call an external system. A story answers the call when the operation
    /// is stubbed, and runs its adapter otherwise. In a saga run that is
    /// interrupted while it waits, the run ends there, as at any of its waits.
    ///
    /// # Errors
    /// The error the system refused with.
    pub async fn call<O: Operation>(&self, operation: O) -> Result<O::Output, O::Error> {
        let called = self.call_ref(operation_ref::<O>(), Val::new(operation)).await;
        let ended = match self.uninterrupted(called).await {
            Ok(value) => typed::<O::Output>(&value, "an answer").map(|output| Ok(output.clone())),
            Err(error) => typed::<O::Error>(&error, "an error").map(|error| Err(error.clone())),
        };
        match ended {
            Ok(ended) => ended,
            Err(fault) => die(self.runtime(), fault.to_string()).await,
        }
    }

    /// Start a saga run, or get the run already started with this key: it is
    /// given none of these effects' services. A saga the model does not run
    /// ends the task with a defect.
    pub async fn start<S: Saga>(&self, _: S, key: impl Into<String>, input: S::Input) -> Run<S> {
        self.held(self.model().saga_of(&Key::of::<S>())).await;
        self.launch::<S>(key.into(), input)
    }

    pub(crate) fn launch<S: Saga>(&self, key: String, input: S::Input) -> Run<S> {
        self.launch_at(S::NAME, key.clone(), Val::new(input));
        Run::new(self.clone(), key)
    }

    /// The run of a saga with this key, started or not: upstream's `get`. A
    /// saga the model does not run ends the task with a defect.
    pub async fn saga<S: Saga>(&self, _: S, key: impl Into<String>) -> Run<S> {
        self.held(self.model().saga_of(&Key::of::<S>())).await;
        Run::new(self.clone(), key.into())
    }

    async fn signalled<S: Signal>(&self, timeout: Option<Duration>) -> Option<S::Value> {
        let waited = self.await_signal(&Name::of_static(S::NAME), timeout).await;
        let value = self.uninterrupted(waited).await?;
        if let Some(value) = value.downcast_ref::<S::Value>() {
            return Some(value.clone());
        }
        let why =
            format!("the signal {} was given {value:?}, which is not a value of its type", S::NAME);
        die(self.runtime(), why).await
    }

    /// In a saga: wait for the signal `S`, however long it takes.
    pub async fn wait<S: Signal>(&self, _: S) -> S::Value {
        match self.signalled::<S>(None).await {
            Some(value) => value,
            None => die(self.runtime(), "a wait without a deadline ended".to_string()).await,
        }
    }

    /// In a saga: wait for the signal `S`, or `None` once `timeout` has passed on the clock.
    pub async fn wait_for<S: Signal>(&self, _: S, timeout: Duration) -> Option<S::Value> {
        self.signalled::<S>(Some(timeout)).await
    }

    /// Hold the task's turn while its host works: the future is pending
    /// once, and nothing else runs until the task is polled again, which the
    /// host arranges (it wakes the task's waker when its own work settles).
    /// A policy or saga whose body runs in another language's event loop
    /// holds its turn while that loop runs.
    pub async fn hold(&self) {
        hold_turn(self.runtime()).await;
    }

    /// End the task with a defect, as a call that dies does: the future
    /// never completes, so it answers any type.
    pub async fn defect<T>(&self, defect: impl Into<Defect>) -> T {
        die(self.runtime(), defect).await
    }

    /// End the task interrupted (upstream's `Effect.interrupt`): a saga run
    /// ends [`SagaStatus::Interrupted`](crate::saga::SagaStatus::Interrupted), and a policy's reaction fails, as
    /// one waiting for a run that was interrupted does. The future never
    /// completes, so it answers any type.
    pub async fn interrupted<T>(&self) -> T {
        interrupt(self.runtime()).await
    }
}

/// When a scheduled command is due, and optionally the id it is scheduled
/// under. A `Timestamp` or a `Duration` converts. See [the module's example](crate::effects#examples).
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    pub(crate) when: When,
    pub(crate) id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum When {
    At(Timestamp),
    After(Duration),
}

impl Due {
    /// When the clock reaches `at`.
    #[must_use]
    pub fn at(at: Timestamp) -> Due {
        Due { when: When::At(at), id: None }
    }
    /// Once `after` has passed on the clock.
    #[must_use]
    pub fn after(after: Duration) -> Due {
        Due { when: When::After(after), id: None }
    }
    /// Under this id on its instance, to replace or unschedule it by: `stall:t-1`.
    #[must_use]
    pub fn id(self, id: impl Into<String>) -> Due {
        Due { id: Some(id.into()), ..self }
    }
}

impl From<Timestamp> for Due {
    fn from(at: Timestamp) -> Due {
        Due::at(at)
    }
}

impl From<Duration> for Due {
    fn from(after: Duration) -> Due {
        Due::after(after)
    }
}

/// What scheduling a command returns (upstream's `ScheduleReceipt`).
/// See [the module's example](crate::effects#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleReceipt {
    /// The id given in [`Due::id`], or the one derived for the command.
    pub command_id: String,
    /// When the command is due: the time it is sent at.
    pub at: Timestamp,
}

/// Why unscheduling a command cancelled nothing (upstream's `AlreadyExecuted`,
/// `AlreadyCancelled` and `NotScheduled`, Aggregate.ts). See [the module's
/// example](crate::effects#examples) of a schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnscheduleError {
    /// The command ran first: a deadline that fired before it was cancelled.
    AlreadyExecuted {
        /// The instance's stream.
        stream: StreamRef,
        /// The id it was scheduled under.
        command_id: String,
    },
    /// The command was cancelled already.
    AlreadyCancelled {
        /// The instance's stream.
        stream: StreamRef,
        /// The id it was scheduled under.
        command_id: String,
    },
    /// Nothing was ever scheduled under the id on the instance.
    NotScheduled {
        /// The instance's stream.
        stream: StreamRef,
        /// The id named.
        command_id: String,
    },
}

impl UnscheduleError {
    /// Upstream's tag, the variant's name.
    pub(crate) fn tag(&self) -> &'static str {
        match self {
            UnscheduleError::AlreadyExecuted { .. } => "AlreadyExecuted",
            UnscheduleError::AlreadyCancelled { .. } => "AlreadyCancelled",
            UnscheduleError::NotScheduled { .. } => "NotScheduled",
        }
    }

    pub(crate) fn named(&self) -> (&StreamRef, &str) {
        match self {
            UnscheduleError::AlreadyExecuted { stream, command_id }
            | UnscheduleError::AlreadyCancelled { stream, command_id }
            | UnscheduleError::NotScheduled { stream, command_id } => (stream, command_id),
        }
    }
}

impl fmt::Display for UnscheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            UnscheduleError::AlreadyExecuted { .. } => "already ran",
            UnscheduleError::AlreadyCancelled { .. } => "was already cancelled",
            UnscheduleError::NotScheduled { .. } => "was never scheduled",
        };
        let (stream, command_id) = self.named();
        write!(f, "{}: the command under {command_id} on {stream} {what}", self.tag())
    }
}

impl std::error::Error for UnscheduleError {}
