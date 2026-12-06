//! What a policy or a saga of a model defined at run time acts through: the
//! effects of a typed one, naming commands by their tags and everything else
//! by name.

use crate::aggregate::{Receipt, Refused};
use crate::dynamic::EntryVal;
use crate::message::Defect;
use crate::rewrite::{
    CompactReceipt, CompactionLossy, InvariantBroken, RewriteOptions, RewriteReceipt,
};
use crate::runtime::{
    Decided, Due, Effects, Resource, RunKey, ScheduleReceipt, SignalKey, UnscheduleError, die,
    hold_turn, interrupt,
};
use crate::saga::{Interrupted, SagaStatus};
use crate::story::saga_status_val;
use crate::telemetry::SpanContext;
use std::any::Any;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use super::{Key, Name, OperationKey, OperationRef, RunCause, ServiceKey, StreamRef, Val};

mod sealed {
    /// Only [`Effects`](crate::effects::Effects) has dynamic effects.
    pub trait Sealed {}
    impl Sealed for crate::effects::Effects {}
}

/// [`Effects`] for a model defined at run time: each method names a command
/// by its tag, an aggregate instance by its stream, an operation by its
/// [`OperationRef`], and a view, a stream, a saga, a signal, a rewrite or a
/// compaction by its name, and answers with [`Val`]s. A name finds only a
/// block declared without a Rust type, as a [`DynScenario`](super::DynScenario)'s does.
///
/// The time, the vault and sleeping are [`Effects`]' own:
/// [`now`](Effects::now), [`shred`](Effects::shred), [`open`](Effects::open),
/// [`seal`](Effects::seal) and [`sleep`](Effects::sleep).
pub trait DynEffects: sealed::Sealed {
    /// These effects, with a service provided under a key to the commands
    /// sent through them, replacing one under that key.
    #[must_use]
    fn with_service(&self, key: ServiceKey, value: Rc<dyn Any>) -> Effects;

    /// These effects, acting in a span the host opened inside the one the
    /// policy's reaction or the saga run runs in (a host language's own
    /// span around a send, say): what they send, schedule, unschedule, call,
    /// rewrite or compact is that span's child, and a saga run they start
    /// links to it. The tracer the story records with minted `span`; the
    /// runtime only passes it on. Annotations still go to the runtime's span.
    #[must_use]
    fn in_span(&self, span: SpanContext) -> Effects;

    /// In a saga run's handler: what started the run (its flow, and the span
    /// it was started in), for a handler that observes its runs
    /// ([`SagaSpec::observes_runs`](super::SagaSpec::observes_runs)) to trace
    /// it with. `None` outside a saga run.
    fn run_cause(&self) -> Option<RunCause>;

    /// Send a command to what decides a command of its tag: its reply and
    /// the streams it was decided on, or its rejection. One nothing in the
    /// model decides ends the task with a defect. In a saga, a step of its own.
    fn send_val(&self, command: Val) -> impl Future<Output = Result<Receipt<Val>, Val>>;

    /// [`send_val`](Self::send_val), under an id of the caller's (see
    /// [`Effects::send_as`]): its rejection, or
    /// [`Refused::CommandIdReused`] for an id another command was sent under.
    fn send_val_as(
        &self,
        command_id: &str,
        command: Val,
    ) -> impl Future<Output = Result<Receipt<Val>, Refused<Val>>>;

    /// Send a command later (see [`Effects::schedule`]). Only an aggregate's
    /// command is scheduled: another ends the task with a defect.
    fn schedule_val(&self, command: Val, due: Due) -> impl Future<Output = ScheduleReceipt>;

    /// Cancel a pending scheduled command on an aggregate instance by the
    /// id it was scheduled under (see [`Effects::unschedule`]).
    ///
    /// # Errors
    /// Why there was nothing to cancel.
    fn unschedule_on(&self, stream: &StreamRef, id: &str) -> Result<(), UnscheduleError>;

    /// Call an external operation the model declares
    /// ([`ModelSpec::operation`](super::ModelSpec::operation)): a story
    /// answers it when it stubs it, and runs its adapter otherwise: its
    /// output, or the error the system refused with. An operation the model
    /// does not declare ends the task with a defect.
    ///
    /// Like every wait of a saga run here, it answers `Err(Interrupted)`
    /// once the run is interrupted ([`interrupt_saga`](Self::interrupt_saga)),
    /// and the handler stops where it waits: it undoes what it did, as
    /// upstream's compensations do, and ends with
    /// [`interrupted`](Self::interrupted).
    fn call_op(
        &self,
        operation: &OperationRef,
        args: Val,
    ) -> impl Future<Output = Result<Result<Val, Val>, Interrupted>>;

    /// An aggregate instance's state now: its initial state when it recorded
    /// nothing, or `None` when the model has no aggregate of the stream's name.
    fn state_of(&self, stream: &StreamRef) -> Option<Val>;

    /// One key of a view now, if any event reached it.
    fn view_of(&self, view: &Name, key: &str) -> Option<Val>;

    /// Every entry appended to a stream key so far, in order.
    fn entries_of(&self, stream: &Name, key: &str) -> Vec<EntryVal>;

    /// Start a run of a saga under a key, unless one runs there already. A
    /// saga the model does not run ends the task with a defect.
    fn start_saga(&self, saga: &Name, key: &str, input: Val) -> impl Future<Output = ()>;

    /// Where the run of a saga under a key is.
    fn saga_status(&self, saga: &Name, key: &str) -> impl Future<Output = SagaStatus<Val, Val>>;

    /// Wait for the run of a saga under a key to end (see [`Run::result`](crate::saga::Run::result)):
    /// its output, or its rejection; `Err(Interrupted)` once that run is
    /// interrupted (upstream's `Run.result` is), or this task's own run is.
    fn saga_result(
        &self,
        saga: &Name,
        key: &str,
    ) -> impl Future<Output = Result<Result<Val, Val>, Interrupted>>;

    /// Interrupt the run of a saga under a key (see [`Run::interrupt`](crate::saga::Run::interrupt)).
    fn interrupt_saga(&self, saga: &Name, key: &str) -> impl Future<Output = ()>;

    /// Complete a signal the run of a saga under a key waits for, or will.
    fn signal_saga(
        &self,
        saga: &Name,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> impl Future<Output = ()>;

    /// Run the model's rewrite `rewrite` on an aggregate instance, with its
    /// input and options (see [`Effects::rewrite_with`]).
    fn rewrite_on(
        &self,
        stream: &StreamRef,
        rewrite: &Name,
        input: Val,
        options: RewriteOptions,
    ) -> impl Future<Output = Result<RewriteReceipt, InvariantBroken>>;

    /// Compact an aggregate instance now with the model's compaction
    /// `compaction` (see [`Effects::compact`]).
    fn compact_on(
        &self,
        stream: &StreamRef,
        compaction: &Name,
    ) -> impl Future<Output = Result<CompactReceipt, CompactionLossy>>;

    /// In a saga: wait for a signal, however long it takes; `Err(Interrupted)`
    /// once the run is interrupted.
    fn wait_signal(&self, signal: &Name) -> impl Future<Output = Result<Val, Interrupted>>;

    /// In a saga: wait for a signal, or `None` once `timeout` has passed on
    /// the clock; `Err(Interrupted)` once the run is interrupted.
    fn wait_signal_for(
        &self,
        signal: &Name,
        timeout: Duration,
    ) -> impl Future<Output = Result<Option<Val>, Interrupted>>;

    /// Wait until this much time has passed on the clock; in a saga run,
    /// `Err(Interrupted)` once the run is interrupted.
    fn sleep_for(&self, duration: Duration) -> impl Future<Output = Result<(), Interrupted>>;

    /// Hold the task's turn while its host works: the future is pending
    /// once, and nothing else runs until the task is polled again, which the
    /// host arranges (it wakes the task's waker when its own work settles).
    /// A policy or saga whose body runs in another language's event loop
    /// holds its turn while that loop runs.
    fn hold(&self) -> impl Future<Output = ()>;

    /// End the task with a defect, as a call that dies does: the future
    /// never completes, so it answers any type.
    fn defect<T>(&self, defect: impl Into<Defect>) -> impl Future<Output = T>;

    /// End the task interrupted (upstream's `Effect.interrupt`): a saga run
    /// ends [`SagaStatus::Interrupted`], and a policy's reaction fails, as
    /// one waiting for a run that was interrupted does. The future never
    /// completes, so it answers any type.
    fn interrupted<T>(&self) -> impl Future<Output = T>;
}

impl DynEffects for Effects {
    fn with_service(&self, key: ServiceKey, value: Rc<dyn Any>) -> Effects {
        let mut services = self.services().clone();
        services.insert(key, value);
        self.serving(services)
    }

    fn in_span(&self, span: SpanContext) -> Effects {
        self.hosted_in(span)
    }

    fn run_cause(&self) -> Option<RunCause> {
        Effects::run_cause(self)
    }

    async fn send_val(&self, command: Val) -> Result<Receipt<Val>, Val> {
        let name = Name::new(command.tag());
        receipt_val(
            self.send_keyed(&Key::Named(name.clone()), &name, command)
                .await,
        )
    }

    async fn send_val_as(
        &self,
        command_id: &str,
        command: Val,
    ) -> Result<Receipt<Val>, Refused<Val>> {
        let name = Name::new(command.tag());
        let decided = self
            .send_keyed_as(&Key::Named(name.clone()), &name, command, command_id)
            .await
            .map_err(Refused::CommandIdReused)?;
        receipt_val(decided).map_err(Refused::Rejected)
    }

    async fn schedule_val(&self, command: Val, due: Due) -> ScheduleReceipt {
        let name = Name::new(command.tag());
        self.schedule_keyed(&Key::Named(name.clone()), &name, command, due)
            .await
    }

    fn unschedule_on(&self, stream: &StreamRef, id: &str) -> Result<(), UnscheduleError> {
        self.unschedule_at(stream, id)
    }

    async fn call_op(
        &self,
        operation: &OperationRef,
        args: Val,
    ) -> Result<Result<Val, Val>, Interrupted> {
        let undeclared = {
            let inner = self.runtime();
            let inner = inner.borrow();
            let declared = matches!(operation.key, OperationKey::Type(_))
                || inner.model.operations.iter().any(|spec| spec.is(operation));
            (!declared).then(|| {
                format!(
                    "the model {} has no external operation {}",
                    inner.model.name,
                    operation.full_name()
                )
            })
        };
        if let Some(problem) = undeclared {
            return die(&self.runtime(), problem).await;
        }
        self.call_ref(operation.clone(), args).await
    }

    fn state_of(&self, stream: &StreamRef) -> Option<Val> {
        let inner = self.reading(Resource::Stream(stream.clone()));
        let name = stream.origin().name();
        let aggregate = inner
            .model
            .aggregate_of(name, &Key::Named(name.clone()))
            .ok()?;
        Some(inner.state(aggregate, stream.key()))
    }

    fn view_of(&self, view: &Name, key: &str) -> Option<Val> {
        let inner = self.reading(Resource::Stream(StreamRef::view(view.clone(), key)));
        inner.views.get(&(view.clone(), key.to_string())).cloned()
    }

    fn entries_of(&self, stream: &Name, key: &str) -> Vec<EntryVal> {
        let inner = self.reading(Resource::Entries {
            stream: stream.clone(),
            key: key.to_string(),
        });
        inner
            .entries
            .get(&(stream.clone(), key.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    async fn start_saga(&self, saga: &Name, key: &str, input: Val) {
        self.known_saga(saga, &Key::Named(saga.clone())).await;
        self.launch_at(saga, key.to_string(), input);
    }

    async fn saga_status(&self, saga: &Name, key: &str) -> SagaStatus<Val, Val> {
        self.known_saga(saga, &Key::Named(saga.clone())).await;
        saga_status_val(self.run_status(&RunKey::new(saga.clone(), key)).as_ref())
    }

    async fn saga_result(&self, saga: &Name, key: &str) -> Result<Result<Val, Val>, Interrupted> {
        self.known_saga(saga, &Key::Named(saga.clone())).await;
        self.run_ended(&RunKey::new(saga.clone(), key)).await
    }

    async fn interrupt_saga(&self, saga: &Name, key: &str) {
        self.known_saga(saga, &Key::Named(saga.clone())).await;
        self.interrupt_run(&RunKey::new(saga.clone(), key));
    }

    async fn signal_saga(&self, saga: &Name, key: &str, signal: &Name, value: Val) {
        self.known_saga(saga, &Key::Named(saga.clone())).await;
        let signal = SignalKey {
            run: RunKey::new(saga.clone(), key),
            signal: signal.clone(),
        };
        self.signal_run(signal, value);
    }

    async fn rewrite_on(
        &self,
        stream: &StreamRef,
        rewrite: &Name,
        input: Val,
        options: RewriteOptions,
    ) -> Result<RewriteReceipt, InvariantBroken> {
        self.rewrite_val(
            stream.origin().name(),
            rewrite,
            &Key::Named(rewrite.clone()),
            stream.key(),
            &input,
            options,
        )
        .await
    }

    async fn compact_on(
        &self,
        stream: &StreamRef,
        compaction: &Name,
    ) -> Result<CompactReceipt, CompactionLossy> {
        self.compact_val(
            stream.origin().name(),
            compaction,
            &Key::Named(compaction.clone()),
            stream.key(),
        )
        .await
    }

    async fn wait_signal(&self, signal: &Name) -> Result<Val, Interrupted> {
        if let Some(value) = self.await_signal(signal, None).await? {
            return Ok(value);
        }
        let defect = "a wait without a deadline ended".to_string();
        die(&self.runtime(), defect).await
    }

    async fn wait_signal_for(
        &self,
        signal: &Name,
        timeout: Duration,
    ) -> Result<Option<Val>, Interrupted> {
        let deadline = self.now().saturating_add(timeout).millis();
        self.await_signal(signal, Some(deadline)).await
    }

    async fn sleep_for(&self, duration: Duration) -> Result<(), Interrupted> {
        self.slept(duration).await
    }

    async fn hold(&self) {
        hold_turn(&self.runtime()).await;
    }

    async fn defect<T>(&self, defect: impl Into<Defect>) -> T {
        die(&self.runtime(), defect).await
    }

    async fn interrupted<T>(&self) -> T {
        interrupt(&self.runtime()).await
    }
}

/// A command's receipt from how it was decided, or its rejection.
fn receipt_val(decided: Decided) -> Result<Receipt<Val>, Val> {
    match decided {
        Decided::Accepted {
            reply,
            commits,
            events,
        } => Ok(Receipt {
            reply,
            commits,
            events,
        }),
        Decided::Rejected(rejection) => Err(rejection),
    }
}
