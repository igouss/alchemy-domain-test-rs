//! A host of a model defined at run time: each operation names a command
//! by its tag, an aggregate instance by its stream, an operation by its
//! [`OperationRef`], and a view, a stream, a query, a saga, a signal, a
//! rewrite or a compaction by its name, and answers with [`Val`]s.

use crate::aggregate::Receipt;
use crate::definition::BlockKind;
use crate::dynamic::{EntryVal, Fault, Key, Name, OperationRef, ServiceKey, StreamRef, Val};
use crate::message::{Defect, Exit};
use crate::query::PageOptions;
use crate::rewrite::{CompactReceipt, RewriteOptions, RewriteReceipt};
use crate::runtime::{Adapter, Decided};
use crate::saga::SagaStatus;
use crate::story::{Sending, saga_status_val};
use crate::telemetry::SpanContext;
use std::any::Any;
use std::future::Future;
use std::rc::Rc;

use super::revisions::{Compacting, Rewriting};
use super::{
    Caller, CompactError, Due, Host, HostBuilder, QueryError, RewriteError, SagaError,
    SagaExecution, ScheduleError, ScheduleReceipt, SendError, SendOptions, StoredEvent,
    UnscheduleError,
};

mod sealed {
    /// Only a [`Host`](crate::host::Host) and its builder are dynamic.
    pub trait Sealed {}
    impl Sealed for crate::host::Host {}
    impl Sealed for crate::host::HostBuilder {}
}

/// A [`HostBuilder`] for a model defined at run time: it adapts an
/// operation by its [`OperationRef`], and provides a service by its name.
pub trait DynHostBuilder: sealed::Sealed + Sized {
    /// Run an external operation through this adapter: how the call ends,
    /// or the fault of the adapter, which halts the host.
    #[must_use]
    fn adapt_operation<F, Fut>(self, operation: &OperationRef, adapter: F) -> HostBuilder
    where
        F: Fn(Val) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static;

    /// Run an external operation through an adapter that observes its own
    /// calls (records each call's span and count itself): it is given the
    /// call's arguments and the span of the task making the call.
    #[must_use]
    fn adapt_operation_observing<F, Fut>(self, operation: &OperationRef, adapter: F) -> HostBuilder
    where
        F: Fn(Val, Option<SpanContext>) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static;

    /// Provide a service by its name to every call, replacing one of that name.
    #[must_use]
    fn provide_named(self, service: impl Into<Name>, value: impl Any) -> HostBuilder;
}

impl DynHostBuilder for HostBuilder {
    fn adapt_operation<F, Fut>(mut self, operation: &OperationRef, adapter: F) -> HostBuilder
    where
        F: Fn(Val) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static,
    {
        let adapter = Adapter {
            call: Rc::new(move |args, _| Box::pin(adapter(args))),
            observes_calls: false,
        };
        self.wiring.adapters.insert(operation.key.clone(), adapter);
        self
    }

    fn adapt_operation_observing<F, Fut>(
        mut self,
        operation: &OperationRef,
        adapter: F,
    ) -> HostBuilder
    where
        F: Fn(Val, Option<SpanContext>) -> Fut + 'static,
        Fut: Future<Output = Result<Exit<Val, Val>, Fault>> + 'static,
    {
        let adapter = Adapter {
            call: Rc::new(move |args, span| Box::pin(adapter(args, span))),
            observes_calls: true,
        };
        self.wiring.adapters.insert(operation.key.clone(), adapter);
        self
    }

    fn provide_named(mut self, service: impl Into<Name>, value: impl Any) -> HostBuilder {
        self.services
            .insert(ServiceKey::Named(service.into()), Rc::new(value));
        self
    }
}

/// A [`Host`] of a model defined at run time. A name finds only a block
/// declared without a Rust type, as a [`DynScenario`](crate::dynamic::DynScenario)'s does.
pub trait DynHost: sealed::Sealed {
    /// Send a command to what decides a command of its tag: see [`Host::send_with`].
    ///
    /// # Errors
    /// Its rejection, or why it could not be decided.
    fn send_val(&self, command: Val, options: SendOptions) -> Result<Receipt<Val>, SendError<Val>>;

    /// Send a command later: see [`Host::schedule_with`].
    ///
    /// # Errors
    /// A decision decides it, or nothing in the model does.
    fn schedule_val(
        &self,
        command: Val,
        due: Due,
        caller: &Caller,
    ) -> Result<ScheduleReceipt, ScheduleError>;

    /// Cancel a pending scheduled command on an instance, by a caller: see
    /// [`Host::unschedule_with`].
    ///
    /// # Errors
    /// Why there was nothing to cancel.
    fn unschedule_on(
        &self,
        stream: &StreamRef,
        id: &str,
        caller: &Caller,
    ) -> Result<(), UnscheduleError>;

    /// An aggregate instance's state now: its initial state when it recorded nothing.
    ///
    /// # Errors
    /// A defect: the model has no aggregate of the stream's name.
    fn state_on(&self, stream: &StreamRef) -> Result<Val, Defect>;

    /// The number of an instance's last event: 0 when it recorded nothing.
    ///
    /// # Errors
    /// As [`state_on`](Self::state_on).
    fn version_on(&self, stream: &StreamRef) -> Result<u64, Defect>;

    /// The events an instance holds, each with its number.
    ///
    /// # Errors
    /// As [`state_on`](Self::state_on).
    fn events_on(&self, stream: &StreamRef) -> Result<Vec<StoredEvent<Val>>, Defect>;

    /// One key of a view now, if any event reached it.
    ///
    /// # Errors
    /// A defect: the model has no such view.
    fn view_on(&self, view: &Name, key: &str) -> Result<Option<Val>, Defect>;

    /// Every entry appended to a stream key so far, in order.
    ///
    /// # Errors
    /// A defect: the model has no such stream.
    fn entries_on(&self, stream: &Name, key: &str) -> Result<Vec<EntryVal>, Defect>;

    /// Ask a query its input, as a caller, for a page of a paged one.
    ///
    /// # Errors
    /// Its rejection of the caller, or why it did not answer.
    fn query_on(
        &self,
        query: &Name,
        input: &Val,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Val, QueryError<Val>>;

    /// Run the model's rewrite `rewrite` on an instance, with its input and
    /// options: see [`Host::rewrite_with`].
    ///
    /// # Errors
    /// An invariant it would break, or why it could not run.
    fn rewrite_on(
        &self,
        stream: &StreamRef,
        rewrite: &Name,
        input: Val,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, RewriteError>;

    /// Compact an instance now with the model's compaction `compaction`, by
    /// a caller: see [`Host::compact_with`].
    ///
    /// # Errors
    /// A roll-up that would lose state, or why it could not run.
    fn compact_on(
        &self,
        stream: &StreamRef,
        compaction: &Name,
        caller: &Caller,
    ) -> Result<CompactReceipt, CompactError>;

    /// Start a run of a saga under a key, unless one runs there already.
    ///
    /// # Errors
    /// A defect: the model runs no such saga.
    fn start_on(
        &self,
        saga: &Name,
        key: &str,
        input: Val,
        caller: &Caller,
    ) -> Result<SagaExecution, Defect>;

    /// Where the run of a saga under a key is.
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    fn status_on(&self, saga: &Name, key: &str) -> Result<SagaStatus<Val, Val>, Defect>;

    /// Interrupt the run of a saga under a key: see [`Host::interrupt`].
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    fn interrupt_on(&self, saga: &Name, key: &str) -> Result<(), Defect>;

    /// Wait for the run of a saga under a key to end: see [`Host::result`].
    fn result_on(
        &self,
        saga: &Name,
        key: &str,
    ) -> impl Future<Output = Result<Val, SagaError<Val>>>;

    /// Complete a signal the run of a saga under a key waits for, or will.
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    fn signal_on(&self, saga: &Name, key: &str, signal: &Name, value: Val) -> Result<(), Defect>;
}

impl DynHost for Host {
    fn send_val(&self, command: Val, options: SendOptions) -> Result<Receipt<Val>, SendError<Val>> {
        let sending = Sending::named(command);
        let decided = self
            .send_keyed(&sending.key, &sending.name, sending.command, options)
            .map_err(super::commands::Unsent::into_error)?;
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
            Decided::Rejected(rejection) => Err(SendError::Rejected(rejection)),
        }
    }

    fn schedule_val(
        &self,
        command: Val,
        due: Due,
        caller: &Caller,
    ) -> Result<ScheduleReceipt, ScheduleError> {
        let sending = Sending::named(command);
        self.schedule_keyed(&sending.key, &sending.name, sending.command, due, caller)
    }

    fn unschedule_on(
        &self,
        stream: &StreamRef,
        id: &str,
        caller: &Caller,
    ) -> Result<(), UnscheduleError> {
        self.unschedule_at(stream, id, caller)
    }

    fn state_on(&self, stream: &StreamRef) -> Result<Val, Defect> {
        let aggregate = self.aggregate_on(stream)?;
        Ok(self.shared().borrow().state(aggregate, stream.key()))
    }

    fn version_on(&self, stream: &StreamRef) -> Result<u64, Defect> {
        self.aggregate_on(stream)?;
        Ok(self.version_at(stream))
    }

    fn events_on(&self, stream: &StreamRef) -> Result<Vec<StoredEvent<Val>>, Defect> {
        self.aggregate_on(stream)?;
        Ok(self.stored_at(stream))
    }

    fn view_on(&self, view: &Name, key: &str) -> Result<Option<Val>, Defect> {
        let inner = self.shared().borrow();
        (inner.model.view_of(view, &Key::Named(view.clone())))
            .map_err(|why| Defect::new(why.to_string()))?;
        Ok(inner.views.get(&(view.clone(), key.to_string())).cloned())
    }

    fn entries_on(&self, stream: &Name, key: &str) -> Result<Vec<EntryVal>, Defect> {
        let inner = self.shared().borrow();
        let by = Key::Named(stream.clone());
        if !(inner.model.streams.iter()).any(|spec| by.finds(&spec.name, spec.ty)) {
            let absent = inner.model.absent(BlockKind::Stream, stream);
            return Err(Defect::new(absent.to_string()));
        }
        Ok((inner.entries.get(&(stream.clone(), key.to_string())))
            .cloned()
            .unwrap_or_default())
    }

    fn query_on(
        &self,
        query: &Name,
        input: &Val,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Val, QueryError<Val>> {
        self.ask_keyed(&Key::Named(query.clone()), query, input, page, caller)
    }

    fn rewrite_on(
        &self,
        stream: &StreamRef,
        rewrite: &Name,
        input: Val,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, RewriteError> {
        let rewriting = Rewriting {
            aggregate: stream.origin().name(),
            name: rewrite,
            key: &Key::Named(rewrite.clone()),
            id: stream.key(),
            input: &input,
        };
        self.rewrite_keyed(&rewriting, options, caller)
    }

    fn compact_on(
        &self,
        stream: &StreamRef,
        compaction: &Name,
        caller: &Caller,
    ) -> Result<CompactReceipt, CompactError> {
        let compacting = Compacting {
            aggregate: stream.origin().name(),
            name: compaction,
            key: &Key::Named(compaction.clone()),
            id: stream.key(),
        };
        self.compact_keyed(&compacting, caller)
    }

    fn start_on(
        &self,
        saga: &Name,
        key: &str,
        input: Val,
        caller: &Caller,
    ) -> Result<SagaExecution, Defect> {
        self.start_keyed(saga, &Key::Named(saga.clone()), key, input, caller)
    }

    fn status_on(&self, saga: &Name, key: &str) -> Result<SagaStatus<Val, Val>, Defect> {
        let run = self.run_of(saga, &Key::Named(saga.clone()), key)?;
        Ok(saga_status_val(self.shared().borrow().sagas.get(&run)))
    }

    async fn result_on(&self, saga: &Name, key: &str) -> Result<Val, SagaError<Val>> {
        match self.ended(saga, &Key::Named(saga.clone()), key).await? {
            Ok(output) => Ok(output),
            Err(rejection) => Err(SagaError::Rejected(rejection)),
        }
    }

    fn signal_on(&self, saga: &Name, key: &str, signal: &Name, value: Val) -> Result<(), Defect> {
        self.signal_keyed(saga, &Key::Named(saga.clone()), key, signal, value)
    }

    fn interrupt_on(&self, saga: &Name, key: &str) -> Result<(), Defect> {
        self.interrupt_keyed(saga, &Key::Named(saga.clone()), key)
    }
}

impl Host {
    /// The place of the model's aggregate the stream is an instance of.
    fn aggregate_on(&self, stream: &StreamRef) -> Result<usize, Defect> {
        let name = stream.origin().name();
        let model = self.shared().borrow().model.clone();
        model
            .aggregate_of(name, &Key::Named(name.clone()))
            .map_err(|why| Defect::new(why.to_string()))
    }
}

impl Caller {
    /// With a service provided by its name, replacing one of that name.
    #[must_use]
    pub fn provide_named(mut self, service: impl Into<Name>, value: impl Any) -> Caller {
        self.services
            .insert(ServiceKey::Named(service.into()), Rc::new(value));
        self
    }
}
