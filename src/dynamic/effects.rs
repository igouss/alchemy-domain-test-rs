//! What a policy or a saga of a model defined at run time acts through:
//! [`Effects`]' methods that name a command by its tag, an aggregate
//! instance by its stream, an operation by its [`OperationRef`], and a
//! view, a stream, a saga, a signal, a rewrite or a compaction by its name,
//! and answer with [`Val`]s. A name finds only a block declared without a
//! Rust type, as a [`DynStory`](super::DynStory)'s does.

use crate::aggregate::{Receipt, Refused};
use crate::dynamic::{EntryVal, Key};
use crate::effects::{Due, ScheduleReceipt};
use crate::message::Defect;
use crate::rewrite::{
    CompactReceipt, CompactionLossy, InvariantBroken, RewriteOptions, RewriteReceipt,
};
use crate::runtime::{Effects, Resource, RunKey, SignalKey, die, hold_turn, interrupt};
use crate::saga::saga_status_val;
use crate::saga::{Interrupted, SagaStatus};
use std::any::Any;
use std::rc::Rc;
use std::time::Duration;

use super::{Name, OperationKey, OperationRef, StreamRef, Val};

impl Effects {
    /// These effects, with a service provided under `name` to the commands
    /// sent through them, replacing one under that name: how a host whose
    /// services are named at run time provides one.
    #[must_use]
    pub fn with_named(&self, name: Name, value: Rc<dyn Any>) -> Effects {
        self.serving(self.services().clone().with_named(name, value))
    }

    /// Send a command to what decides a command of its tag: its reply and
    /// the streams it was decided on, or its rejection. One nothing in the
    /// model decides ends the task with a defect. In a saga, a step of its own.
    ///
    /// # Errors
    /// Its rejection.
    pub async fn send_val(&self, command: Val) -> Result<Receipt<Val>, Val> {
        self.send_keyed(&Key::named(Name::new(command.tag())), command).await
    }

    /// [`send_val`](Self::send_val), under an id of the caller's (see
    /// [`Effects::send_as`]).
    ///
    /// # Errors
    /// Its rejection, or [`Refused::CommandIdReused`] for an id another
    /// command was sent under.
    pub async fn send_val_as(
        &self,
        command_id: &str,
        command: Val,
    ) -> Result<Receipt<Val>, Refused<Val>> {
        let key = Key::named(Name::new(command.tag()));
        let decided = self
            .send_keyed_as(&key, command, command_id)
            .await
            .map_err(Refused::CommandIdReused)?;
        decided.map_err(Refused::Rejected)
    }

    /// Send a command later (see [`Effects::schedule`]). Only an aggregate's
    /// command is scheduled: another ends the task with a defect.
    pub async fn schedule_val(&self, command: Val, due: Due) -> ScheduleReceipt {
        self.schedule_keyed(&Key::named(Name::new(command.tag())), command, due).await
    }

    /// Call an external operation the model declares
    /// ([`ModelSpec::operation`](super::ModelSpec::operation)): a story
    /// answers it when it stubs it, and runs its adapter otherwise: its
    /// output, or the error the system refused with. An operation the model
    /// does not declare ends the task with a defect.
    ///
    /// Like every wait of a saga run here, it answers `Err(Interrupted)`
    /// once the run is interrupted ([`interrupt_saga`](Self::interrupt_saga)),
    /// and the handler stops where it waits, and ends with
    /// [`interrupted`](Self::interrupted); its compensations
    /// ([`compensate`](Self::compensate)) run then.
    ///
    /// # Errors
    /// The run was interrupted.
    pub async fn call_op(
        &self,
        operation: &OperationRef,
        args: Val,
    ) -> Result<Result<Val, Val>, Interrupted> {
        let model = self.model();
        let declared = matches!(operation.key, OperationKey::Type(_))
            || model.operations.iter().any(|spec| spec.is(operation));
        if !declared {
            let problem = format!(
                "the model {} has no external operation {}",
                model.name,
                operation.full_name()
            );
            return die(self.runtime(), problem).await;
        }
        self.call_ref(operation.clone(), args).await
    }

    /// An aggregate instance's state now: its initial state when it recorded
    /// nothing. An aggregate the model does not have ends the task with a defect.
    pub async fn state_of(&self, stream: &StreamRef) -> Val {
        let key = Key::named(stream.origin().name().clone());
        let aggregate = self.held(self.model().aggregate_of(&key)).await;
        let inner = self.reading(Resource::Stream(stream.clone()));
        inner.state(self.model(), aggregate, stream.key())
    }

    /// One key of a view now, if any event reached it. A view the model
    /// does not have ends the task with a defect.
    pub async fn view_of(&self, view: &Name, key: &str) -> Option<Val> {
        self.held(self.model().view_of(&Key::named(view.clone()))).await;
        let inner = self.reading(Resource::Stream(StreamRef::view(view.clone(), key)));
        inner.views.get(&(view.clone(), key.to_string())).cloned()
    }

    /// Every entry appended to a stream key so far, in order. A stream the
    /// model does not have ends the task with a defect.
    pub async fn entries_of(&self, stream: &Name, key: &str) -> Vec<EntryVal> {
        self.held(self.model().stream_of(&Key::named(stream.clone()))).await;
        let inner =
            self.reading(Resource::Entries { stream: stream.clone(), key: key.to_string() });
        inner.entries.get(&(stream.clone(), key.to_string())).cloned().unwrap_or_default()
    }

    /// Start a run of a saga under a key, unless one runs there already: it is
    /// given none of these effects' services. A saga the model does not run
    /// ends the task with a defect.
    pub async fn start_saga(&self, saga: &Name, key: &str, input: Val) {
        self.held(self.model().saga_of(&Key::named(saga.clone()))).await;
        self.launch_at(saga, key.to_string(), input);
    }

    /// Where the run of a saga under a key is.
    pub async fn saga_status(&self, saga: &Name, key: &str) -> SagaStatus<Val, Val> {
        self.held(self.model().saga_of(&Key::named(saga.clone()))).await;
        saga_status_val(self.run_status(&RunKey::new(saga.clone(), key)).as_ref())
    }

    /// Wait for the run of a saga under a key to end (see [`Run::result`](crate::saga::Run::result)):
    /// its output, or its rejection.
    ///
    /// # Errors
    /// That run is interrupted (upstream's `Run.result` is), or this task's own run is.
    pub async fn saga_result(
        &self,
        saga: &Name,
        key: &str,
    ) -> Result<Result<Val, Val>, Interrupted> {
        self.held(self.model().saga_of(&Key::named(saga.clone()))).await;
        self.run_ended(&RunKey::new(saga.clone(), key)).await
    }

    /// Interrupt the run of a saga under a key (see [`Run::interrupt`](crate::saga::Run::interrupt)).
    pub async fn interrupt_saga(&self, saga: &Name, key: &str) {
        self.held(self.model().saga_of(&Key::named(saga.clone()))).await;
        self.interrupt_run(&RunKey::new(saga.clone(), key));
    }

    /// Complete a signal the run of a saga under a key waits for, or will.
    pub async fn signal_saga(&self, saga: &Name, key: &str, signal: &Name, value: Val) {
        self.held(self.model().saga_of(&Key::named(saga.clone()))).await;
        let signal = SignalKey { run: RunKey::new(saga.clone(), key), signal: signal.clone() };
        self.signal_run(signal, value);
    }

    /// Run the model's rewrite `rewrite` on an aggregate instance, with its
    /// input and options (see [`Effects::rewrite_with`]).
    ///
    /// # Errors
    /// An invariant it would break.
    pub async fn rewrite_on(
        &self,
        stream: &StreamRef,
        rewrite: &Name,
        input: &Val,
        options: RewriteOptions,
    ) -> Result<RewriteReceipt, InvariantBroken> {
        let (aggregate, key) = (stream.origin().name(), Key::named(rewrite.clone()));
        (self.rewrite_val(aggregate, &key, stream.key(), input, options)).await
    }

    /// Compact an aggregate instance now with the model's compaction
    /// `compaction` (see [`Effects::compact`]).
    ///
    /// # Errors
    /// A roll-up that would lose state.
    pub async fn compact_on(
        &self,
        stream: &StreamRef,
        compaction: &Name,
    ) -> Result<CompactReceipt, CompactionLossy> {
        let (aggregate, key) = (stream.origin().name(), Key::named(compaction.clone()));
        self.compact_val(aggregate, &key, stream.key()).await
    }

    /// In a saga: wait for a signal, however long it takes.
    ///
    /// # Errors
    /// The run was interrupted.
    pub async fn wait_signal(&self, signal: &Name) -> Result<Val, Interrupted> {
        if let Some(value) = self.await_signal(signal, None).await? {
            return Ok(value);
        }
        let defect = "a wait without a deadline ended".to_string();
        die(self.runtime(), defect).await
    }

    /// In a saga: wait for a signal, or `None` once `timeout` has passed on the clock.
    ///
    /// # Errors
    /// The run was interrupted.
    pub async fn wait_signal_for(
        &self,
        signal: &Name,
        timeout: Duration,
    ) -> Result<Option<Val>, Interrupted> {
        self.await_signal(signal, Some(timeout)).await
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
    /// ends [`SagaStatus::Interrupted`], and a policy's reaction fails, as
    /// one waiting for a run that was interrupted does. The future never
    /// completes, so it answers any type.
    pub async fn interrupted<T>(&self) -> T {
        interrupt(self.runtime()).await
    }
}
