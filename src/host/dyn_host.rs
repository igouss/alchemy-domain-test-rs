//! A host of a model defined at run time: each operation names a command
//! by its tag, an aggregate instance by its stream, an operation by its
//! [`OperationRef`], and a view, a stream, a query, a saga, a signal, a
//! rewrite or a compaction by its name, and answers with [`Val`]s.

use crate::aggregate::Receipt;
use crate::definition::NotInModel;
use crate::dynamic::{
    EntryVal, Key, Name, OperationAdapter, OperationRef, ServiceKey, StreamRef, Val,
};
use crate::query::PageOptions;
use crate::rewrite::{CompactReceipt, RewriteOptions, RewriteReceipt};
use crate::saga::SagaStatus;
use crate::saga::saga_status_val;
use crate::story::Sending;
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
    /// Run an external operation through this adapter (see
    /// [`OperationAdapter`]): a fault of the adapter halts the host.
    #[must_use]
    fn adapt_operation(self, operation: &OperationRef, adapter: OperationAdapter) -> HostBuilder;

    /// Provide a service by its name to every call, replacing one of that name.
    #[must_use]
    fn provide_named(self, service: impl Into<Name>, value: impl Any) -> HostBuilder;
}

impl DynHostBuilder for HostBuilder {
    fn adapt_operation(self, operation: &OperationRef, adapter: OperationAdapter) -> HostBuilder {
        self.wired(|wiring| wiring.adapt(operation.key.clone(), adapter))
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
    /// The model has no aggregate of the stream's name.
    fn state_on(&self, stream: &StreamRef) -> Result<Val, NotInModel>;

    /// The number of an instance's last event: 0 when it recorded nothing.
    ///
    /// # Errors
    /// As [`state_on`](Self::state_on).
    fn version_on(&self, stream: &StreamRef) -> Result<u64, NotInModel>;

    /// The events an instance holds, each with its number.
    ///
    /// # Errors
    /// As [`state_on`](Self::state_on).
    fn events_on(&self, stream: &StreamRef) -> Result<Vec<StoredEvent<Val>>, NotInModel>;

    /// One key of a view now, if any event reached it.
    ///
    /// # Errors
    /// The model has no such view.
    fn view_on(&self, view: &Name, key: &str) -> Result<Option<Val>, NotInModel>;

    /// Every entry appended to a stream key so far, in order.
    ///
    /// # Errors
    /// The model has no such stream.
    fn entries_on(&self, stream: &Name, key: &str) -> Result<Vec<EntryVal>, NotInModel>;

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
    /// The model runs no such saga.
    fn start_on(
        &self,
        saga: &Name,
        key: &str,
        input: Val,
        caller: &Caller,
    ) -> Result<SagaExecution, NotInModel>;

    /// Where the run of a saga under a key is.
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    fn status_on(&self, saga: &Name, key: &str) -> Result<SagaStatus<Val, Val>, NotInModel>;

    /// Interrupt the run of a saga under a key: see [`Host::interrupt`].
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    fn interrupt_on(&self, saga: &Name, key: &str) -> Result<(), NotInModel>;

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
    fn signal_on(
        &self,
        saga: &Name,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> Result<(), NotInModel>;
}

impl DynHost for Host {
    fn send_val(&self, command: Val, options: SendOptions) -> Result<Receipt<Val>, SendError<Val>> {
        let sending = Sending::named(command);
        self.send_keyed(&sending.key, &sending.name, sending.command, options)
            .map_err(|error| error.map_rejected(|never| match never {}))?
            .map_err(SendError::Rejected)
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

    fn state_on(&self, stream: &StreamRef) -> Result<Val, NotInModel> {
        let aggregate = self.aggregate_on(stream)?;
        Ok(self.rt.borrow().state(aggregate, stream.key()))
    }

    fn version_on(&self, stream: &StreamRef) -> Result<u64, NotInModel> {
        self.aggregate_on(stream)?;
        Ok(self.version_at(stream))
    }

    fn events_on(&self, stream: &StreamRef) -> Result<Vec<StoredEvent<Val>>, NotInModel> {
        self.aggregate_on(stream)?;
        Ok(self.stored_at(stream))
    }

    fn view_on(&self, view: &Name, key: &str) -> Result<Option<Val>, NotInModel> {
        let inner = self.rt.borrow();
        inner.model.view_of(view, &Key::Named(view.clone()))?;
        Ok(inner.views.get(&(view.clone(), key.to_string())).cloned())
    }

    fn entries_on(&self, stream: &Name, key: &str) -> Result<Vec<EntryVal>, NotInModel> {
        let inner = self.rt.borrow();
        inner.model.stream_of(stream, &Key::Named(stream.clone()))?;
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
    ) -> Result<SagaExecution, NotInModel> {
        self.start_keyed(saga, &Key::Named(saga.clone()), key, input, caller)
    }

    fn status_on(&self, saga: &Name, key: &str) -> Result<SagaStatus<Val, Val>, NotInModel> {
        let run = self.run_of(saga, &Key::Named(saga.clone()), key)?;
        Ok(saga_status_val(self.rt.borrow().sagas.get(&run)))
    }

    async fn result_on(&self, saga: &Name, key: &str) -> Result<Val, SagaError<Val>> {
        match self.ended(saga, &Key::Named(saga.clone()), key).await? {
            Ok(output) => Ok(output),
            Err(rejection) => Err(SagaError::Rejected(rejection)),
        }
    }

    fn signal_on(
        &self,
        saga: &Name,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> Result<(), NotInModel> {
        self.signal_keyed(saga, &Key::Named(saga.clone()), key, signal, value)
    }

    fn interrupt_on(&self, saga: &Name, key: &str) -> Result<(), NotInModel> {
        self.interrupt_keyed(saga, &Key::Named(saga.clone()), key)
    }
}

impl Host {
    /// The place of the model's aggregate the stream is an instance of.
    fn aggregate_on(&self, stream: &StreamRef) -> Result<usize, NotInModel> {
        let name = stream.origin().name();
        let model = self.rt.borrow().model.clone();
        model.aggregate_of(name, &Key::Named(name.clone()))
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
