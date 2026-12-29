//! Optional [`proptest`] integration (feature `proptest`): `Arbitrary`
//! implementations for framework value types, a shrinking trace runner on
//! [`Verify`], stateful trace generation, and inductive
//! single-step runners for aggregates, decisions, rewrites, and compactions.
//!
//! # Naming convention
//! - `check_*` functions use [`default_config()`] and panic with a formatted
//!   `Story` counterexample on failure (for concise `#[test]` bodies).
//! - `run_*` functions accept a custom `&Config` and return
//!   `Result<(), InductiveFailure>` (or `Result<(), ProptestFailure>`).

mod inductive;

pub use inductive::{
    InductiveFailure, ProptestCommands, check_aggregate, check_aggregate_with_context,
    check_all_commands, check_compaction, check_decision, check_rewrite, run_aggregate,
    run_aggregate_with_context, run_all_commands, run_compaction, run_decision, run_rewrite,
};

use super::search::Verifiable;
use super::{Action, NotVerified, Report};
use crate::runtime::block_on;
use crate::vault::Sealed;
use crate::{Redacted, Timestamp, Verify};
use proptest::prelude::{Arbitrary, BoxedStrategy, Strategy};
use proptest::test_runner::{Config, TestCaseError, TestError, TestRunner};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

impl Arbitrary for Timestamp {
    type Parameters = ();
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with((): Self::Parameters) -> Self::Strategy {
        (Timestamp::MIN.millis()..=Timestamp::MAX.millis()).prop_map(Timestamp::from_millis).boxed()
    }
}

impl<T: Arbitrary + 'static> Arbitrary for Redacted<T> {
    type Parameters = T::Parameters;
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with(args: Self::Parameters) -> Self::Strategy {
        T::arbitrary_with(args).prop_map(Redacted::new).boxed()
    }
}

impl<T: Arbitrary + 'static> Arbitrary for Sealed<T> {
    type Parameters = T::Parameters;
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with(args: Self::Parameters) -> Self::Strategy {
        (String::arbitrary(), T::arbitrary_with(args))
            .prop_map(|(subject, value)| Sealed::in_test(subject, value))
            .boxed()
    }
}

/// Default [`proptest`] runner configuration: [`Config::default()`] (so all
/// standard `PROPTEST_*` environment variables work automatically) with
/// on-disk regression file persistence disabled.
#[must_use]
pub fn default_config() -> Config {
    Config { failure_persistence: None, ..Config::default() }
}

/// Model-guided trace generator for [`proptest`].
///
/// Implement this on a small abstract state (for example, tracking which IDs
/// have been created, opened, or closed) to generate deep, mostly-valid
/// command sequences that still shrink cleanly on failure.
pub trait TraceModel: Clone + std::fmt::Debug + 'static {
    /// A typed step chosen from the current abstract state.
    type Step: Clone + std::fmt::Debug + 'static;

    /// Strategy producing the next step given the current abstract state, or
    /// `None` if no valid steps remain (ending the trace early).
    fn next_step(&self) -> Option<BoxedStrategy<Self::Step>>;

    /// Advance the abstract state with `step` and return the [`Action`] to run.
    fn step(&mut self, step: Self::Step) -> Action;
}

/// Persistent reverse-ordered action list so `stateful_traces` clones in O(1)
/// at each `prop_flat_map` step instead of copying `Vec<Action>` in O(N²).
#[derive(Clone, Debug)]
struct ActionNode {
    action: Action,
    prev: Option<Rc<ActionNode>>,
}

fn collect_actions(tail: Option<&ActionNode>, len: usize) -> Vec<Action> {
    let mut actions = Vec::with_capacity(len);
    let mut cursor = tail;
    while let Some(node) = cursor {
        actions.push(node.action.clone());
        cursor = node.prev.as_deref();
    }
    actions.reverse();
    actions
}

/// Build a [`proptest`] strategy that generates stateful sequences of up to
/// `max_len` [`Action`]s driven by `initial`, shrinking both trace length and
/// individual step arguments on failure.
///
/// Plugs directly into [`Verify::proptest`].
pub fn stateful_traces<M: TraceModel>(initial: M, max_len: usize) -> BoxedStrategy<Vec<Action>> {
    (0..=max_len)
        .prop_flat_map(move |len| {
            let mut strategy =
                proptest::strategy::Just((initial.clone(), None::<Rc<ActionNode>>, 0usize)).boxed();
            for _ in 0..len {
                strategy = strategy
                    .prop_flat_map(|(model, tail, count)| {
                        if let Some(next) = model.next_step() {
                            (proptest::strategy::Just((model, tail, count)), next)
                                .prop_map(|((mut model, tail, count), step)| {
                                    let action = model.step(step);
                                    let next_tail =
                                        Some(Rc::new(ActionNode { action, prev: tail }));
                                    (model, next_tail, count + 1)
                                })
                                .boxed()
                        } else {
                            proptest::strategy::Just((model, tail, count)).boxed()
                        }
                    })
                    .boxed();
            }
            strategy.prop_map(|(_, tail, count)| collect_actions(tail.as_deref(), count))
        })
        .boxed()
}

/// Configurable [`proptest`] trace runner borrowed from a [`Verify`] setup.
///
/// Created via [`Verify::proptest`].
#[derive(Debug)]
pub struct ProptestRunner<'a, Of> {
    verify: &'a Verify<Of>,
    config: Config,
}

impl<Of: Verifiable> Verify<Of> {
    /// Create a [`ProptestRunner`] for running generated [`Action`] traces
    /// against this verification setup with [`default_config()`].
    ///
    /// # Examples
    ///
    /// ```ignore
    /// verify.proptest().check(strategy);
    /// verify.proptest().cases(256).check_with(strategy, |fut| rt.block_on(fut));
    /// ```
    #[must_use]
    pub fn proptest(&self) -> ProptestRunner<'_, Of> {
        ProptestRunner { verify: self, config: default_config() }
    }
}

impl<Of: Verifiable> ProptestRunner<'_, Of> {
    /// Replace the [`proptest`] [`Config`] used by this runner.
    #[must_use]
    pub fn config(mut self, config: Config) -> Self {
        self.config = config;
        self
    }

    /// Set the number of test cases to generate (overrides `PROPTEST_CASES`).
    #[must_use]
    pub fn cases(mut self, cases: u32) -> Self {
        self.config.cases = cases;
        self
    }

    /// Run traces generated by `strategy` using a custom async executor
    /// (`executor`), shrinking any failing trace down to a minimal
    /// [`NotVerified`] report.
    ///
    /// Use this when verifying a [`Driver`](crate::driver::Driver) backed by a
    /// real async runtime (for example, `tokio`, `sqlx`, or HTTP):
    ///
    /// ```ignore
    /// let rt = tokio::runtime::Runtime::new()?;
    /// verify.proptest().cases(128).run_with(strategy, |fut| rt.block_on(fut))?;
    /// ```
    ///
    /// # Errors
    /// Returns the shrunk [`NotVerified`] report if any generated trace breaks
    /// a rule or cannot run, or [`ProptestFailure::Aborted`] if `proptest`
    /// aborts (for example, due to too many rejected cases).
    pub fn run_with<S, F>(&self, strategy: S, executor: F) -> Result<(), ProptestFailure>
    where
        S: Strategy<Value = Vec<Action>>,
        F: Fn(
            Pin<Box<dyn Future<Output = Result<Report, NotVerified>> + '_>>,
        ) -> Result<Report, NotVerified>,
    {
        let mut runner = TestRunner::new(self.config.clone());
        let last_failure = std::cell::RefCell::new(None);
        match runner.run(&strategy, |actions| {
            match executor(Box::pin(self.verify.run_trace_async(actions))) {
                Ok(_) => Ok(()),
                Err(not) => {
                    let msg = not.to_string();
                    *last_failure.borrow_mut() = Some(not);
                    Err(TestCaseError::fail(msg))
                }
            }
        }) {
            Ok(()) => Ok(()),
            Err(TestError::Fail(reason, minimal_actions)) => {
                match executor(Box::pin(self.verify.run_trace_async(minimal_actions))) {
                    Ok(_) => last_failure.into_inner().map_or_else(
                        || Err(ProptestFailure::Aborted(reason.to_string())),
                        |not| Err(ProptestFailure::NotVerified(Box::new(not))),
                    ),
                    Err(not) => Err(ProptestFailure::NotVerified(Box::new(not))),
                }
            }
            Err(TestError::Abort(reason)) => Err(ProptestFailure::Aborted(reason.to_string())),
        }
    }

    /// Run traces generated by `strategy` using a custom async executor and
    /// panic with the shrunk [`NotVerified`] report on failure.
    ///
    /// # Panics
    /// When a generated trace breaks a rule, cannot run, or `proptest` aborts.
    #[track_caller]
    pub fn check_with<S, F>(&self, strategy: S, executor: F)
    where
        S: Strategy<Value = Vec<Action>>,
        F: Fn(
            Pin<Box<dyn Future<Output = Result<Report, NotVerified>> + '_>>,
        ) -> Result<Report, NotVerified>,
    {
        if let Err(err) = self.run_with(strategy, executor) {
            panic!("\n{err}\n");
        }
    }

    /// Run traces generated by `strategy` synchronously on the calling thread,
    /// shrinking any failing trace down to a minimal [`NotVerified`] report.
    ///
    /// For drivers that require an async runtime (such as Tokio), use
    /// [`run_with`](Self::run_with).
    ///
    /// # Errors
    /// Returns the shrunk [`NotVerified`] report if any generated trace breaks
    /// a rule or cannot run, or [`ProptestFailure::Aborted`] if `proptest`
    /// aborts.
    pub fn run<S>(&self, strategy: S) -> Result<(), ProptestFailure>
    where
        S: Strategy<Value = Vec<Action>>,
    {
        self.run_with(strategy, |fut| block_on(fut))
    }

    /// Run traces generated by `strategy` synchronously and panic with the
    /// shrunk [`NotVerified`] report on failure.
    ///
    /// # Panics
    /// When a generated trace breaks a rule, cannot run, or `proptest` aborts.
    #[track_caller]
    pub fn check<S>(&self, strategy: S)
    where
        S: Strategy<Value = Vec<Action>>,
    {
        if let Err(err) = self.run(strategy) {
            panic!("\n{err}\n");
        }
    }
}

/// Why a [`ProptestRunner::run`] or [`ProptestRunner::run_with`] run failed.
#[derive(Debug)]
pub enum ProptestFailure {
    /// A generated trace broke a rule or failed to run (shrunk to a minimal counterexample).
    NotVerified(Box<NotVerified>),
    /// `proptest` aborted before completing (e.g. too many rejected inputs).
    Aborted(String),
}

impl std::fmt::Display for ProptestFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProptestFailure::NotVerified(not) => write!(f, "{not}"),
            ProptestFailure::Aborted(reason) => write!(f, "proptest aborted: {reason}"),
        }
    }
}

impl std::error::Error for ProptestFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ProptestFailure::NotVerified(not) => Some(not),
            ProptestFailure::Aborted(_) => None,
        }
    }
}
