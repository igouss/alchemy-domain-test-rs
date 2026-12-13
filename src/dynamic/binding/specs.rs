//! The builders of a model defined at run time that only the binding calls: what each block
//! declares by tag and name, and how a decision records what its `decide` answered.

use super::super::saga::Adapted;
use super::super::{
    AggregateSpec, CommandSpec, DecisionSpec, DeliveryVal, Fault, ModelSpec, OperationAdapter,
    OperationKey, OperationRef, PolicySourceSpec, PolicySpec, ProjectionSourceSpec, ProjectionSpec,
    QuerySpec, ReadsVal, SagaSpec, StreamSpec, Tags, TriggerVal, Val, Wait,
};
use crate::block::Name;
use crate::telemetry::SpanContext;
use std::future::Future;
use std::rc::Rc;

impl AggregateSpec {
    /// The events it may record, by tag. Recording another (a command's
    /// event, a decision's, history, a roll-up, a rewrite's replacement) is
    /// a `DefinitionError` (`Counter does not declare event 'X'`) of what
    /// recorded it, and records nothing. (Recording one that holds a sealed
    /// value still plain is upstream's `Unsealed`, whatever it declares.)
    #[must_use]
    pub(crate) fn events<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> AggregateSpec {
        self.events = Tags::of(tags);
        self
    }

    #[must_use]
    pub(crate) fn command(mut self, command: CommandSpec) -> AggregateSpec {
        self.commands.push(command);
        self
    }
}

impl CommandSpec {
    /// The events it records, by tag (upstream's command `events`). A
    /// `decide` that answers another is a `DefinitionError`
    /// (`Counter.decide.Add returned 'X', which Add does not declare in
    /// events`) of what sent the command, and nothing it decided commits.
    /// Without it, any of the events its aggregate declares.
    #[must_use]
    pub(crate) fn events<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> CommandSpec {
        self.declares.events = Tags::of(tags);
        self
    }

    /// The rejections it refuses with, by tag (upstream's command
    /// `rejects`). A `decide` that refuses with another is a
    /// `DefinitionError` (`... which Add does not declare in rejects`) of
    /// what sent the command. Without it, any.
    #[must_use]
    pub(crate) fn rejects<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> CommandSpec {
        self.declares.rejects = Tags::of(tags);
        self
    }
}

impl ReadsVal {
    /// Record an event on the instance of the read at `read`. Two reads of
    /// one instance are one instance: what either records commits on it, in
    /// the order recorded.
    ///
    /// # Errors
    /// A [`Fault`] when there is no read at `read`.
    pub(crate) fn record(&self, read: usize, event: Val) -> Result<(), Fault> {
        if read >= self.reads.len() {
            return Err(Fault::new(format!(
                "a decision recorded on read {read}, and it read {}",
                self.reads.len()
            )));
        }
        self.log.borrow_mut().push((read, event));
        Ok(())
    }

    /// Something `decide` answered that is not an event recorded on an
    /// instance it read (an event it did not record on one): upstream's
    /// `UnreadRecord`, a `DefinitionError` (`Transfer returned Sent, which
    /// is not an event recorded with ...`) of what sent the command, met in
    /// its place among what the decision recorded.
    /// Nothing commits. `returned` is how it reads there (upstream's
    /// `String(item._tag ?? item)`).
    pub(crate) fn stray(&mut self, returned: impl Into<String>) {
        let recorded = self.log.borrow().len();
        self.stray.get_or_insert_with(|| (recorded, returned.into()));
    }
}

impl DecisionSpec {
    /// The events its command records, by tag (upstream's command
    /// `events`). Recording another is a `DefinitionError` (`Transfer.decide.Transfer
    /// returned 'X', which Transfer does not declare in events`) of what
    /// sent the command, and nothing commits. Without it, any of the events
    /// the aggregates it reads declare.
    #[must_use]
    pub(crate) fn events<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> DecisionSpec {
        self.declares.events = Tags::of(tags);
        self
    }

    /// The rejections its command refuses with, by tag (upstream's command
    /// `rejects`). Refusing with another is a `DefinitionError` (`... does
    /// not declare in rejects`) of what sent the command. Without it, any.
    #[must_use]
    pub(crate) fn rejects<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> DecisionSpec {
        self.declares.rejects = Tags::of(tags);
        self
    }

    /// An aggregate it may read: the model must host it.
    #[must_use]
    pub(crate) fn reads_aggregate(mut self, aggregate: impl Into<Name>) -> DecisionSpec {
        let aggregate = aggregate.into();
        if !self.aggregates.iter().any(|(known, _)| *known == aggregate) {
            self.aggregates.push((aggregate, None));
        }
        self
    }
}

impl ModelSpec {
    /// An external operation the model's policies and sagas call. A call to
    /// one the model does not declare ends the task with a defect, as
    /// upstream's call to an unknown operation dies. A typed operation needs
    /// no declaration: its type declares it.
    pub(crate) fn operation(mut self, operation: OperationRef) -> Self {
        self.operations.push(operation);
        self
    }
}

impl TriggerVal {
    /// The event as it was delivered to the policy's source, before it was keyed.
    #[must_use]
    pub(crate) fn delivered(&self) -> DeliveryVal<'_> {
        DeliveryVal {
            source: &self.source,
            event: &self.event,
            state: &self.state,
            envelope: self.envelope.envelope(),
        }
    }
}

impl PolicySourceSpec {
    /// The events it reacts to, by tag (upstream's policy `on`): each must
    /// be one its sources emit, or the model is refused. Without it, every
    /// event `reacts` takes.
    #[must_use]
    pub(crate) fn on<N: Into<Name>>(
        mut self,
        tags: impl IntoIterator<Item = N>,
    ) -> PolicySourceSpec {
        self.on = Tags::of(tags);
        self
    }
}

impl PolicySpec {
    /// A source it reacts to: its handler is told the source's index.
    #[must_use]
    pub(crate) fn source(mut self, source: PolicySourceSpec) -> PolicySpec {
        self.sources.push(source);
        self
    }
}

impl ProjectionSpec {
    /// A source it consumes: its handler is told the source's index.
    #[must_use]
    pub(crate) fn source(mut self, source: ProjectionSourceSpec) -> ProjectionSpec {
        self.sources.push(source);
        self
    }

    /// A stream it writes. Each stream has exactly one writer.
    #[must_use]
    pub(crate) fn writes(mut self, stream: StreamSpec) -> ProjectionSpec {
        if !self.writes.contains(&stream) {
            self.writes.push(stream);
        }
        self
    }
}

impl QuerySpec {
    /// It waits for `read` before it answers (upstream's `waitsFor`): the
    /// model must hold it, or it is refused. On this runtime every read is
    /// caught up as soon as a command returns, so nothing waits: the
    /// declaration is checked, and changes no answer.
    #[must_use]
    pub(crate) fn waits_for(mut self, read: Wait) -> QuerySpec {
        self.waits.push((read, None));
        self
    }
}

impl SagaSpec {
    /// Its handler observes its own runs, as upstream's `Saga.toLayer`
    /// wraps every implementation in `observeRun`: it records each run's
    /// span (`Domain.saga`) and its count in `domain.runs` itself, so the
    /// runtime records neither. The handler is told what started the run
    /// instead, to link its span to and to keep the flow; what the run sends, calls
    /// and starts continues the span the host names with
    /// [`Effects::in_span`](crate::Effects::in_span).
    #[must_use]
    pub(crate) fn observes_runs(mut self) -> SagaSpec {
        self.observes_runs = true;
        self
    }
}

impl OperationAdapter {
    /// An adapter that observes its own calls, as upstream's
    /// `ExternalSystem.toLayer` wraps every implementation in `observeOps`:
    /// it records each call's span (`Domain.external`) and its count in
    /// `domain.external.calls` itself, so the runtime records neither. It is
    /// given the call's arguments and the span of the task making the call
    /// (when a tracer records one), which its own span continues.
    pub(crate) fn observing<F, Fut>(adapter: F) -> OperationAdapter
    where
        F: Fn(Val, Option<SpanContext>) -> Fut + 'static,
        Fut: Future<Output = Adapted> + 'static,
    {
        OperationAdapter {
            call: Rc::new(move |args, span| Box::pin(adapter(args, span))),
            observes_calls: true,
        }
    }
}

impl OperationRef {
    /// The operation `name` of the system `system`, as a model defined at
    /// run time declares it: its full name
    /// (`FraudCheck.score`) is what a story stubs or adapts it by.
    pub(crate) fn new(system: impl Into<Name>, name: impl Into<Name>) -> OperationRef {
        let (system, name) = (system.into(), name.into());
        OperationRef {
            shown: Name::new(&format!("{system}.{name}")),
            key: OperationKey { system, name, ty: None },
        }
    }
}
