//! A dynamic story's steps about sagas: `start`, `signal` and `saga`.

use crate::dynamic::{Name, Val};
use crate::model::Services;
use crate::runtime::{RunStatus, Shared, Starting, start};
use crate::saga::{SagaExpected, SagaStatus};
use crate::story::{Named, Step};
use std::fmt::Debug;
use std::rc::Rc;

use super::DynScenario;

/// Where a saga run is, as a step compares it: its output or rejection erased.
pub(crate) fn saga_status_val(run: Option<&RunStatus>) -> SagaStatus<Val, Val> {
    match run {
        None => SagaStatus::NotStarted,
        Some(RunStatus::Running) => SagaStatus::Running,
        Some(RunStatus::Ended(Ok(output))) => SagaStatus::Completed(output.clone()),
        Some(RunStatus::Ended(Err(rejection))) => SagaStatus::Rejected(rejection.clone()),
        Some(RunStatus::Interrupted) => SagaStatus::Interrupted,
        Some(RunStatus::Died(defect)) => SagaStatus::Died(defect.clone()),
    }
}

impl DynScenario {
    /// Start a saga run from outside the model (a policy starts the ones the
    /// model's events cause).
    pub fn start(self, saga: impl Into<Name>, key: &str, input: Val) -> Self {
        self.start_on(Named::of_name(saga.into()), key, input)
    }

    pub(in crate::story) fn start_on(self, saga: Named, key: &str, input: Val) -> Self {
        let run = key.to_string();
        let name = saga.name.clone();
        self.step(Step::Start {
            saga,
            key: key.to_string(),
            start: Rc::new(move |rt: &Shared, services: &Services| {
                // Its own flow; it links to the span the story runs in, if any.
                let parent = rt.borrow().telemetry.story_span().cloned();
                start(
                    rt,
                    Starting {
                        saga: &name,
                        key: run.clone(),
                        input: input.clone(),
                        services,
                        correlation: None,
                        parent,
                    },
                );
            }),
        })
    }

    /// Complete a signal a saga run waits on, then let it run.
    pub fn signal(
        self,
        saga: impl Into<Name>,
        key: &str,
        signal: impl Into<Name>,
        value: Val,
    ) -> Self {
        self.signal_on(Named::of_name(saga.into()), key, signal.into(), value)
    }

    pub(in crate::story) fn signal_on(
        self,
        saga: Named,
        key: &str,
        signal: Name,
        value: Val,
    ) -> Self {
        self.step(Step::Signal {
            saga,
            key: key.to_string(),
            signal,
            value,
        })
    }

    /// Check where a saga run is: a [`SagaStatus`], or [`SagaExpected::Died`]
    /// for a death with any defect. A run that dies fails the story unless a
    /// step asserts its death.
    pub fn saga(
        self,
        saga: impl Into<Name>,
        key: &str,
        expected: impl Into<SagaExpected<Val, Val>>,
    ) -> Self {
        self.saga_on(Named::of_name(saga.into()), key, expected.into())
    }

    pub(in crate::story) fn saga_on(
        self,
        saga: Named,
        key: &str,
        expected: SagaExpected<Val, Val>,
    ) -> Self {
        let shown = expected.clone();
        self.saga_check(saga, key, &shown, move |run| {
            let actual = saga_status_val(run);
            if expected.matches(&actual) {
                Ok(())
            } else {
                Err(format!("{actual:?}"))
            }
        })
    }

    /// A `saga` step: `check` says where the run is (as the report shows
    /// it) when it is not where `expected` says.
    pub(in crate::story) fn saga_check<O: Debug, R: Debug>(
        self,
        saga: Named,
        key: &str,
        expected: &SagaExpected<O, R>,
        check: impl Fn(Option<&RunStatus>) -> Result<(), String> + 'static,
    ) -> Self {
        let wanted = format!("{expected:?}");
        self.step(Step::Saga {
            saga,
            key: key.to_string(),
            status: expected.tag(),
            check: Rc::new(move |run| check(run).map_err(|actual| (wanted.clone(), actual))),
        })
    }
}
