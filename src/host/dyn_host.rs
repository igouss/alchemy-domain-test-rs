//! A host of a model defined at run time: each operation names a command
//! by its tag, an aggregate instance by its stream, an operation by its
//! [`OperationRef`], and a view, a stream, a query, a saga, a signal, a
//! rewrite or a compaction by its name, and answers with [`Val`]s. A name
//! finds only a block declared without a Rust type, as a
//! [`DynStory`](crate::dynamic::DynStory)'s does.

use crate::aggregate::Receipt;
use crate::block::{Name, StreamRef};
use crate::definition::NotInModel;
use crate::dynamic::{Key, OperationAdapter, OperationRef, Val};
use crate::query::PageOptions;
use crate::rewrite::{RewriteOptions, RewriteReceipt};
use crate::saga::SagaStatus;
use crate::saga::saga_status_val;
use crate::story::Sending;
use crate::telemetry::SpanContext;

use super::revisions::Rewriting;
use super::{
    Caller, Due, Host, HostBuilder, QueryError, RewriteError, SagaError, SagaExecution,
    ScheduleError, ScheduleReceipt, SendError, SendOptions, StoredEvent,
};

impl HostBuilder {
    /// Run an external operation of a model defined at run time through
    /// this adapter (see [`OperationAdapter`]): a fault of the adapter halts the host.
    #[must_use]
    pub(crate) fn adapt_operation(
        self,
        operation: &OperationRef,
        adapter: OperationAdapter,
    ) -> HostBuilder {
        self.wired(|wiring| wiring.adapt(operation.key.clone(), adapter))
    }
}

impl Host {
    /// Send a command to what decides a command of its tag: see [`Host::send_with`].
    ///
    /// # Errors
    /// Its rejection, or why it could not be decided.
    pub(crate) fn send_val(
        &self,
        command: Val,
        options: SendOptions,
    ) -> Result<Receipt<Val>, SendError<Val>> {
        let sending = Sending::named(command);
        self.send_keyed(&sending.key, sending.command, options)
            .map_err(|error| error.map_rejected(|never| match never {}))?
            .map_err(SendError::Rejected)
    }

    /// Send a command later: see [`Host::schedule_with`].
    ///
    /// # Errors
    /// A decision decides it, or nothing in the model does.
    pub(crate) fn schedule_val(
        &self,
        command: Val,
        due: Due,
        caller: &Caller,
    ) -> Result<ScheduleReceipt, ScheduleError> {
        let sending = Sending::named(command);
        self.schedule_keyed(&sending.key, sending.command, due, caller)
    }

    /// An aggregate instance's state now: its initial state when it recorded nothing.
    ///
    /// # Errors
    /// The model has no aggregate of the stream's name.
    pub(crate) fn state_on(&self, stream: &StreamRef) -> Result<Val, NotInModel> {
        let aggregate = self.aggregate_on(stream)?;
        Ok(self.rt.state().state(self.model(), aggregate, stream.key()))
    }

    /// The number of an instance's last event: 0 when it recorded nothing.
    ///
    /// # Errors
    /// As [`state_on`](Self::state_on).
    pub(crate) fn version_on(&self, stream: &StreamRef) -> Result<u64, NotInModel> {
        self.aggregate_on(stream)?;
        Ok(self.version_at(stream))
    }

    /// The events an instance holds, each with its number.
    ///
    /// # Errors
    /// As [`state_on`](Self::state_on).
    pub(crate) fn events_on(
        &self,
        stream: &StreamRef,
    ) -> Result<Vec<StoredEvent<Val>>, NotInModel> {
        self.aggregate_on(stream)?;
        Ok(self.stored_at(stream))
    }

    /// One key of a view now, if any event reached it.
    ///
    /// # Errors
    /// The model has no such view.
    pub(crate) fn view_on(&self, view: &Name, key: &str) -> Result<Option<Val>, NotInModel> {
        self.model().view_of(&Key::named(view.clone()))?;
        let inner = self.rt.state();
        Ok(inner.views.get(&(view.clone(), key.to_string())).cloned())
    }

    /// Ask a query its input, as a caller, for a page of a paged one.
    ///
    /// # Errors
    /// Its rejection of the caller, or why it did not answer.
    pub(crate) fn query_on(
        &self,
        query: &Name,
        input: &Val,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Val, QueryError<Val>> {
        self.ask_keyed(&Key::named(query.clone()), input, page, caller)
    }

    /// Run the model's rewrite `rewrite` on an instance, with its input and
    /// options: see [`Host::rewrite_with`].
    ///
    /// # Errors
    /// An invariant it would break, or why it could not run.
    pub(crate) fn rewrite_on(
        &self,
        stream: &StreamRef,
        rewrite: &Name,
        input: &Val,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, RewriteError> {
        let rewriting = Rewriting {
            aggregate: stream.origin().name(),
            key: &Key::named(rewrite.clone()),
            id: stream.key(),
            input,
        };
        self.rewrite_keyed(&rewriting, options, caller)
    }

    /// Start a run of a saga under a key, unless one runs there already:
    /// see [`Host::start`]. It links to `span`, if given.
    ///
    /// # Errors
    /// The model runs no such saga.
    pub(crate) fn start_on(
        &self,
        saga: &Name,
        key: &str,
        input: Val,
        span: Option<&SpanContext>,
    ) -> Result<SagaExecution, NotInModel> {
        self.start_keyed(&Key::named(saga.clone()), key, input, span)
    }

    /// Where the run of a saga under a key is.
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    pub(crate) fn status_on(
        &self,
        saga: &Name,
        key: &str,
    ) -> Result<SagaStatus<Val, Val>, NotInModel> {
        let run = self.run_of(&Key::named(saga.clone()), key)?;
        Ok(saga_status_val(self.rt.state().sagas.get(&run)))
    }

    /// Wait for the run of a saga under a key to end: see [`Host::result`].
    ///
    /// # Errors
    /// Its rejection, its death, its interruption, or the model runs no such saga.
    pub(crate) async fn result_on(&self, saga: &Name, key: &str) -> Result<Val, SagaError<Val>> {
        match self.ended(&Key::named(saga.clone()), key).await? {
            Ok(output) => Ok(output),
            Err(rejection) => Err(SagaError::Rejected(rejection)),
        }
    }

    /// Complete a signal the run of a saga under a key waits for, or will.
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    pub(crate) fn signal_on(
        &self,
        saga: &Name,
        key: &str,
        signal: &Name,
        value: Val,
    ) -> Result<(), NotInModel> {
        self.signal_keyed(&Key::named(saga.clone()), key, signal, value)
    }

    /// Interrupt the run of a saga under a key: see [`Host::interrupt`].
    ///
    /// # Errors
    /// As [`start_on`](Self::start_on).
    pub(crate) fn interrupt_on(&self, saga: &Name, key: &str) -> Result<(), NotInModel> {
        self.interrupt_keyed(&Key::named(saga.clone()), key)
    }

    /// The place of the model's aggregate the stream is an instance of.
    fn aggregate_on(&self, stream: &StreamRef) -> Result<usize, NotInModel> {
        (self.model()).aggregate_of(&Key::named(stream.origin().name().clone()))
    }
}

/// What only the wasm binding asks of a host by name.
#[cfg(feature = "wasm")]
mod binding {
    use crate::block::{Name, StreamRef};
    use crate::definition::NotInModel;
    use crate::dynamic::{EntryVal, Key, ServiceKey};
    use crate::host::revisions::Compacting;
    use crate::host::{Caller, CompactError, Host, HostBuilder};
    use crate::rewrite::CompactReceipt;
    use std::any::Any;
    use std::rc::Rc;

    impl HostBuilder {
        /// Provide a service by its name to every call, replacing one of that name.
        #[must_use]
        pub(crate) fn provide_named(
            mut self,
            service: impl Into<Name>,
            value: impl Any,
        ) -> HostBuilder {
            self.services.insert(ServiceKey::Named(service.into()), Rc::new(value));
            self
        }
    }

    impl Host {
        /// Every entry appended to a stream key so far, in order.
        ///
        /// # Errors
        /// The model has no such stream.
        pub(crate) fn entries_on(
            &self,
            stream: &Name,
            key: &str,
        ) -> Result<Vec<EntryVal>, NotInModel> {
            self.model().stream_of(&Key::named(stream.clone()))?;
            let inner = self.rt.state();
            Ok((inner.entries.get(&(stream.clone(), key.to_string()))).cloned().unwrap_or_default())
        }

        /// Compact an instance now with the model's compaction `compaction`, by
        /// a caller: see [`Host::compact_with`].
        ///
        /// # Errors
        /// A roll-up that would lose state, or why it could not run.
        pub(crate) fn compact_on(
            &self,
            stream: &StreamRef,
            compaction: &Name,
            caller: &Caller,
        ) -> Result<CompactReceipt, CompactError> {
            let compacting = Compacting {
                aggregate: stream.origin().name(),
                key: &Key::named(compaction.clone()),
                id: stream.key(),
            };
            self.compact_keyed(&compacting, caller)
        }
    }

    impl Caller {
        /// With a service provided by its name, replacing one of that name.
        #[must_use]
        pub(crate) fn provide_named(mut self, service: impl Into<Name>, value: impl Any) -> Caller {
            self.services.insert(ServiceKey::Named(service.into()), Rc::new(value));
            self
        }
    }
}
