//! Optional [`bolero`] integration (feature `bolero`): `TypeGenerator`
//! implementations for framework value types, a trace runner on
//! [`Verify`], stateful trace generation, and inductive
//! single-step helpers that run fast in `cargo test`, under coverage-guided
//! fuzzers (`cargo bolero test --engine libfuzzer`), or as formal proofs
//! (`cargo bolero test --engine kani`).
//!
//! # Examples
//!
//! Pair `bolero::check!()` directly with [`Verify::bolero`] or
//! [`check_aggregate_with_context`] inside any `#[test]`:
//!
//! ```ignore
//! #[test]
//! fn account_withdraw_never_overdraws() {
//!     bolero::check!()
//!         .with_type::<(AccountState, WithdrawMoney, CurrentActor, Timestamp)>()
//!         .for_each(|(state, cmd, actor, now)| {
//!             alchemy_domain_test::verify::bolero::check_aggregate_with_context::<Account, _>(
//!                 state, cmd, actor, *now,
//!             );
//!         });
//! }
//! ```

mod inductive;

pub use inductive::{
    AllCommandsGenerator, BoleroCommands, StepOutcome, all_commands, all_commands_with,
    check_aggregate, check_aggregate_with_context, check_compaction, check_decision, check_rewrite,
};

use super::search::Verifiable;
use super::{Action, NotVerified, Report};
use crate::vault::Sealed;
use crate::{Redacted, Timestamp, Verify};
use bolero::Driver;
use bolero::generator::{TypeGenerator, ValueGenerator, produce};
use std::borrow::Borrow;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::pin::Pin;

/// An unwind-safe handle to a [`Verify`] setup for use inside
/// `bolero::check!()` closures.
///
/// Each call to [`check_trace`](Self::check_trace) or
/// [`run_trace`](Self::run_trace) executes on a fresh runtime or driver
/// session without mutating the underlying [`Verify`] configuration.
#[derive(Debug)]
pub struct TraceRunner<'a, Of>(AssertUnwindSafe<&'a Verify<Of>>);

impl<Of: Verifiable> Verify<Of> {
    /// Borrow this verification setup as a [`TraceRunner`] that satisfies
    /// `bolero`'s `RefUnwindSafe` bound inside `bolero::check!()` closures.
    #[must_use]
    pub fn bolero(&self) -> TraceRunner<'_, Of> {
        TraceRunner(AssertUnwindSafe(self))
    }
}

impl<Of: Verifiable> TraceRunner<'_, Of> {
    /// Run one explicit sequence of actions asynchronously against the borrowed
    /// [`Verify`] setup. Accepts owned iterators (`Vec<Action>`) or borrowed
    /// slices (`&[Action]` / `&Vec<Action>`).
    ///
    /// Use this with your test's async runtime (such as
    /// `rt.block_on(runner.run_trace_async(actions))`) when driving a real
    /// DB-backed or HTTP-backed [`Driver`](crate::driver::Driver).
    ///
    /// # Errors
    /// What the trace breaks, or what of the check was not done.
    pub async fn run_trace_async(
        &self,
        actions: impl IntoIterator<Item = impl Borrow<Action>>,
    ) -> Result<Report, NotVerified> {
        self.0.0.run_trace_async(actions).await
    }

    /// Run one explicit sequence of actions using a custom async executor.
    ///
    /// # Errors
    /// What the trace breaks, or what of the check was not done.
    pub fn run_trace_with<F>(
        &self,
        actions: impl IntoIterator<Item = impl Borrow<Action>>,
        executor: F,
    ) -> Result<Report, NotVerified>
    where
        F: FnOnce(
            Pin<Box<dyn Future<Output = Result<Report, NotVerified>> + '_>>,
        ) -> Result<Report, NotVerified>,
    {
        executor(Box::pin(self.run_trace_async(actions)))
    }

    /// Run one explicit sequence of actions using a custom async executor and
    /// panic with the report if any rule is broken.
    ///
    /// # Panics
    /// When the trace breaks a rule or cannot run.
    #[track_caller]
    pub fn check_trace_with<F>(
        &self,
        actions: impl IntoIterator<Item = impl Borrow<Action>>,
        executor: F,
    ) where
        F: FnOnce(
            Pin<Box<dyn Future<Output = Result<Report, NotVerified>> + '_>>,
        ) -> Result<Report, NotVerified>,
    {
        if let Err(not) = self.run_trace_with(actions, executor) {
            panic!("\n{not}\n");
        }
    }

    /// Run one explicit sequence of actions against the borrowed [`Verify`] setup.
    /// Accepts owned iterators (`Vec<Action>`) or borrowed slices
    /// (`&[Action]` / `&Vec<Action>`).
    ///
    /// # Errors
    /// What the trace breaks, or what of the check was not done.
    pub fn run_trace(
        &self,
        actions: impl IntoIterator<Item = impl Borrow<Action>>,
    ) -> Result<Report, NotVerified> {
        self.0.0.run_trace(actions)
    }

    /// Run one explicit sequence of actions and panic with the report if any
    /// rule is broken. Accepts owned iterators (`Vec<Action>`) or borrowed
    /// slices (`&[Action]` / `&Vec<Action>`).
    ///
    /// # Panics
    /// When the trace breaks a rule or cannot run.
    #[track_caller]
    pub fn check_trace(&self, actions: impl IntoIterator<Item = impl Borrow<Action>>) {
        self.0.0.check_trace(actions);
    }
}

impl TypeGenerator for Timestamp {
    fn generate<D: Driver>(driver: &mut D) -> Option<Self> {
        let millis = produce::<i64>()
            .with()
            .bounds(Timestamp::MIN.millis()..=Timestamp::MAX.millis())
            .generate(driver)?;
        Some(Timestamp::from_millis(millis))
    }
}

impl<T: TypeGenerator> TypeGenerator for Redacted<T> {
    fn generate<D: Driver>(driver: &mut D) -> Option<Self> {
        Some(Redacted::new(T::generate(driver)?))
    }
}

impl<T: TypeGenerator> TypeGenerator for Sealed<T> {
    fn generate<D: Driver>(driver: &mut D) -> Option<Self> {
        let subject = <String as TypeGenerator>::generate(driver)?;
        let value = T::generate(driver)?;
        Some(Sealed::in_test(subject, value))
    }
}

/// Model-guided trace generator for [`bolero`].
///
/// Implement this on a small abstract state (for example, tracking which IDs
/// have been created or closed) to fuzz deep, mostly-valid command sequences
/// under `cargo test`, `cargo bolero test --engine libfuzzer`, or
/// `cargo bolero test --engine kani`.
pub trait TraceModel: Clone + std::fmt::Debug + 'static {
    /// Generate the next [`Action`] from `driver` and advance the abstract
    /// state. Return `None` to end the trace early or when `driver` cannot
    /// produce another step.
    fn next_action<D: Driver>(&mut self, driver: &mut D) -> Option<Action>;
}

/// A [`ValueGenerator`] that produces stateful `Vec<Action>` traces of up to
/// `max_len` steps driven by a [`TraceModel`].
#[derive(Debug)]
pub struct StatefulTracesGenerator<M> {
    initial: M,
    max_len: usize,
}

impl<M: TraceModel> ValueGenerator for StatefulTracesGenerator<M> {
    type Output = Vec<Action>;

    fn generate<D: Driver>(&self, driver: &mut D) -> Option<Self::Output> {
        let len = produce::<usize>().with().bounds(0..=self.max_len).generate(driver)?;
        let mut model = self.initial.clone();
        let mut actions = Vec::with_capacity(len);
        for _ in 0..len {
            let Some(action) = model.next_action(driver) else {
                break;
            };
            actions.push(action);
        }
        Some(actions)
    }
}

/// Build a [`bolero`] generator producing stateful `Vec<Action>` traces of up
/// to `max_len` steps from `initial`.
///
/// Plugs directly into `bolero::check!().with_generator(stateful_traces(...))`
/// and [`TraceRunner::check_trace`] / [`TraceRunner::check_trace_with`].
#[must_use]
pub fn stateful_traces<M: TraceModel>(initial: M, max_len: usize) -> StatefulTracesGenerator<M> {
    StatefulTracesGenerator { initial, max_len }
}
