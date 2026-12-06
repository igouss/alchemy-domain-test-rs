//! Effects: what a policy or a saga does, through the [`Effects`] it is
//! given: send commands, call external operations, start and signal sagas,
//! read views and streams, run rewrites and compactions, schedule commands
//! ([`Due`]), sleep and wait for signals. [`all`], [`join`] and [`race`]
//! wait on several at once.
//!
//! Each typed method names a command, an operation, a saga or a read by its
//! type, and goes through the runtime's own, which knows them by name and value.

pub use crate::concurrent::{all, join, race};
pub use crate::runtime::{Due, Effects, ScheduleReceipt, UnscheduleError, Unscheduled};

use crate::aggregate::lower::state_of;
use crate::aggregate::{Aggregate, Ref};
use crate::aggregate::{Command, Receipt, Refused, receipt};
use crate::dynamic::{Key, Name, StreamRef, Val};
use crate::message::typed;
use crate::projection::{Entry, Stream};
use crate::rewrite::{
    CompactReceipt, Compaction, CompactionLossy, InvariantBroken, Rewrite, RewriteOptions,
    RewriteReceipt,
};
use crate::runtime::{Resource, die};
use crate::saga::{Operation, Run, Saga, Signal, operation_ref};
use crate::view::View;
use std::time::Duration;

impl Effects {
    /// These effects, with a service provided to the commands sent through
    /// them: what a command's middleware would provide for a caller.
    #[must_use]
    pub fn with<T: 'static>(&self, service: T) -> Effects {
        self.serving(self.services().clone().with(service))
    }

    /// Send a command: its reply, or the rejection it was refused with.
    ///
    /// # Errors
    /// The rejection the command was refused with.
    pub async fn send<C: Command>(&self, command: C) -> Result<Receipt<C::Reply>, C::Rejection> {
        let decided = self
            .send_keyed(&Key::of::<C>(), C::NAME, Val::new(command))
            .await;
        match receipt::<C>(decided) {
            Ok(outcome) => outcome,
            Err(problem) => die(&self.runtime(), problem).await,
        }
    }

    /// [`send`](Self::send), under an id of the caller's (upstream's
    /// `send(command, { commandId })`): sent again under it, it is answered
    /// its first receipt, with its events as they are now, and decided no
    /// more; another command under it is not applied.
    ///
    /// # Errors
    /// Its rejection, or [`Refused::CommandIdReused`].
    pub async fn send_as<C: Command>(
        &self,
        command_id: impl Into<String>,
        command: C,
    ) -> Result<Receipt<C::Reply>, Refused<C::Rejection>> {
        let decided = self
            .send_keyed_as(
                &Key::of::<C>(),
                C::NAME,
                Val::new(command),
                &command_id.into(),
            )
            .await
            .map_err(Refused::CommandIdReused)?;
        match receipt::<C>(decided) {
            Ok(outcome) => outcome.map_err(Refused::Rejected),
            Err(problem) => die(&self.runtime(), problem).await,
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
        self.schedule_keyed(&Key::of::<C>(), C::NAME, Val::new(command), due.into())
            .await
    }

    /// Cancel a pending scheduled command by the id it was scheduled under
    /// (the one its receipt has). Once this succeeds the command never runs.
    ///
    /// # Errors
    /// [`UnscheduleError::AlreadyExecuted`] when the command ran first,
    /// [`UnscheduleError::AlreadyCancelled`] when it was cancelled before, and
    /// [`UnscheduleError::NotScheduled`] when nothing was scheduled under that id.
    pub fn unschedule<A: Aggregate>(
        &self,
        instance: &Ref<A>,
        id: &str,
    ) -> Result<(), UnscheduleError> {
        self.unschedule_at(&instance.stream(), id)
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
        self.rewrite_with(instance, rewrite, RewriteOptions::default())
            .await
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
            <R::Aggregate as Aggregate>::NAME,
            R::NAME,
            &Key::of::<R>(),
            instance.id(),
            &Val::new(rewrite),
            options,
        )
        .await
    }

    /// Compact one instance now (upstream's `client.compact`) with the
    /// model's compaction `C`: commit its roll-up, archive what it replaces
    /// and remove it. The run's own `C`, which the model built, runs.
    ///
    /// # Errors
    /// [`CompactionLossy`] when folding the roll-up does not give the state
    /// back: nothing changed.
    pub async fn compact<C: Compaction>(
        &self,
        instance: &Ref<C::Aggregate>,
    ) -> Result<CompactReceipt, CompactionLossy> {
        self.compact_val(
            <C::Aggregate as Aggregate>::NAME,
            C::NAME,
            &Key::of::<C>(),
            instance.id(),
        )
        .await
    }

    /// An aggregate instance's state now.
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        state_of(&self.reading(Resource::Stream(instance.stream())), instance)
    }

    /// One key of a view now, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, key: &str) -> Option<V::State> {
        let inner = self.reading(Resource::Stream(StreamRef::view(V::NAME, key)));
        inner.world().view::<V>(key).cloned()
    }

    /// Every entry appended to a stream key so far, in order: its latest is
    /// the key's current value.
    #[must_use]
    pub fn entries<St: Stream>(&self, key: &str) -> Vec<Entry<St>> {
        let inner = self.reading(Resource::Entries {
            stream: Name::of_static(St::NAME),
            key: key.to_string(),
        });
        inner.world().entries::<St>(key)
    }

    /// Call an external system. A story answers the call when the operation
    /// is stubbed, and runs its adapter otherwise. In a saga run that is
    /// interrupted while it waits, the run ends there, as at any of its waits.
    ///
    /// # Errors
    /// The error the system refused with.
    pub async fn call<O: Operation>(&self, operation: O) -> Result<O::Output, O::Error> {
        let called = self
            .call_ref(operation_ref::<O>(), Val::new(operation))
            .await;
        let ended = match self.uninterrupted(called).await {
            Ok(value) => typed::<O::Output>(&value, "an answer").map(|output| Ok(output.clone())),
            Err(error) => typed::<O::Error>(&error, "an error").map(|error| Err(error.clone())),
        };
        match ended {
            Ok(ended) => ended,
            Err(fault) => die(&self.runtime(), fault.to_string()).await,
        }
    }

    /// Start a saga run, or get the run already started with this key. A
    /// saga the model does not run ends the task with a defect.
    pub async fn start<S: Saga>(&self, key: impl Into<String>, input: S::Input) -> Run<S> {
        self.known_saga(S::NAME, &Key::of::<S>()).await;
        self.launch::<S>(key.into(), input)
    }

    /// Start a run of `S`, the model's saga of its name, under a key: see
    /// [`launch_at`](Self::launch_at).
    pub(crate) fn launch<S: Saga>(&self, key: String, input: S::Input) -> Run<S> {
        self.launch_at(S::NAME, key.clone(), Val::new(input));
        Run::new(self.clone(), key)
    }

    /// The run of a saga with this key, started or not: upstream's `get`. A
    /// saga the model does not run ends the task with a defect.
    pub async fn saga<S: Saga>(&self, key: impl Into<String>) -> Run<S> {
        self.known_saga(S::NAME, &Key::of::<S>()).await;
        Run::new(self.clone(), key.into())
    }

    /// In a saga: wait for a signal, until `deadline` if given.
    async fn signalled<S: Signal>(&self, deadline: Option<i64>) -> Option<S::Value> {
        let waited = self.await_signal(&Name::of_static(S::NAME), deadline).await;
        let value = self.uninterrupted(waited).await?;
        if let Some(value) = value.downcast_ref::<S::Value>() {
            return Some(value.clone());
        }
        let why = format!(
            "the signal {} was given {value:?}, which is not a value of its type",
            S::NAME
        );
        die(&self.runtime(), why).await
    }

    /// In a saga: wait for a signal, however long it takes.
    pub async fn wait<S: Signal>(&self) -> S::Value {
        match self.signalled::<S>(None).await {
            Some(value) => value,
            None => {
                die(
                    &self.runtime(),
                    "a wait without a deadline ended".to_string(),
                )
                .await
            }
        }
    }

    /// In a saga: wait for a signal, or `None` once `timeout` has passed on the clock.
    pub async fn wait_for<S: Signal>(&self, timeout: Duration) -> Option<S::Value> {
        let deadline = self.now().saturating_add(timeout).millis();
        self.signalled::<S>(Some(deadline)).await
    }
}
