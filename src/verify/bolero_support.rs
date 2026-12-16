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

use super::search::Verifiable;
use super::{
    Action, NotVerified, Report, StepViolation, check_aggregate_step_catching,
    check_compaction_step_catching, check_decision_invariants, check_decision_step_catching,
    check_invariants, check_rewrite_step_catching,
};
use crate::context::Context;
use crate::decision::{Decision, DecisionStates};
use crate::model::Services;
use crate::rewrite::{Compaction, Rewrite};
use crate::vault::Sealed;
use crate::{Aggregate, Command, Cx, Handles, Redacted, Timestamp, Verify};
use bolero::Driver;
use bolero::generator::{TypeGenerator, ValueGenerator, produce};
use std::borrow::Borrow;
use std::future::Future;
use std::marker::PhantomData;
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

/// Check one inductive step of `A` for a command `C` with no request context
/// (`Context = ()`), designed to be called inside `bolero::check!()`.
///
/// States that do not satisfy `A::invariants()` are skipped; valid states are
/// checked with [`check_aggregate_step_catching`] and panic on any broken
/// invariant, broken transition, or caught panic.
///
/// # Panics
/// When `command` breaks an invariant or transition of `A`, or panics, from a
/// valid `state`.
#[track_caller]
pub fn check_aggregate<A, C>(state: &A::State, command: &C, now: Timestamp)
where
    A: Aggregate + Handles<C>,
    C: Command<Context = ()>,
{
    check_aggregate_with_context::<A, C>(state, command, &(), now);
}

/// Check one inductive step of `A` for a command `C` declaring any [`Context`]
/// (single [`RequestContext`](crate::RequestContext) or tuple), designed to be
/// called inside `bolero::check!()`.
///
/// States that do not satisfy `A::invariants()` are skipped; valid states are
/// checked with [`check_aggregate_step_catching`] and panic on any broken
/// invariant, broken transition, or caught panic.
///
/// # Panics
/// When `command` breaks an invariant or transition of `A`, or panics, from a
/// valid `state`.
#[track_caller]
pub fn check_aggregate_with_context<A, C>(
    state: &A::State,
    command: &C,
    context: &C::Context,
    now: Timestamp,
) where
    A: Aggregate + Handles<C>,
    C: Command,
{
    if check_invariants::<A>(state).is_err() {
        return;
    }
    let services = Context::provide(context, Services::default());
    let Ok(cx) = Cx::new(now, "bolero", &services).declaring::<C::Context>() else {
        panic!("request context was not provided");
    };
    if let Err(violation) = check_aggregate_step_catching::<A, C>(state, command, &cx) {
        panic!("\n{violation}\n");
    }
}

/// Outcome of one inductive single-step check generated by [`all_commands`] or
/// [`all_commands_with`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepOutcome(Result<(), StepViolation>);

impl StepOutcome {
    /// Return the underlying result (`Ok(())` or `Err(&StepViolation)`).
    ///
    /// # Errors
    /// Returns the [`StepViolation`] if the generated step broke a rule or
    /// panicked.
    pub fn as_result(&self) -> Result<(), &StepViolation> {
        self.0.as_ref().copied()
    }

    /// Panic with the formatted [`StepViolation`] (including its `Story`
    /// counterexample snippet) if this step failed.
    ///
    /// # Panics
    /// When the generated step broke an invariant, transition, or panicked.
    #[track_caller]
    pub fn assert_ok(&self) {
        if let Err(violation) = &self.0 {
            panic!("\n{violation}\n");
        }
    }
}

/// A list of commands an aggregate handles whose commands and declared request
/// contexts all implement [`TypeGenerator`], allowing [`all_commands`] to
/// exercise every command listed in [`Aggregate::Commands`] at compile time.
///
/// Implemented for `()`, any single command `C` with `C: TypeGenerator` and
/// `C::Context: TypeGenerator`, and tuples of up to six command lists (nest
/// tuples for more), mirroring [`Aggregate::Commands`].
pub trait BoleroCommands<A: Aggregate>: 'static {
    /// Number of commands in this list.
    const COUNT: usize;

    /// Generate and check the command at `index` (where `index < Self::COUNT`).
    /// Returns `None` if `driver` could not produce a command or context.
    fn check_at<D: Driver>(
        index: usize,
        state: &A::State,
        now: Timestamp,
        driver: &mut D,
    ) -> Option<Result<(), StepViolation>>;
}

impl<A: Aggregate> BoleroCommands<A> for () {
    const COUNT: usize = 0;

    fn check_at<D: Driver>(
        _: usize,
        _: &A::State,
        _: Timestamp,
        _: &mut D,
    ) -> Option<Result<(), StepViolation>> {
        Some(Ok(()))
    }
}

impl<A, C> BoleroCommands<A> for C
where
    A: Aggregate + Handles<C>,
    C: Command + TypeGenerator,
    C::Context: TypeGenerator,
{
    const COUNT: usize = 1;

    fn check_at<D: Driver>(
        _: usize,
        state: &A::State,
        now: Timestamp,
        driver: &mut D,
    ) -> Option<Result<(), StepViolation>> {
        let command = C::generate(driver)?;
        let ctx = <C::Context as TypeGenerator>::generate(driver)?;
        let services = Context::provide(&ctx, Services::default());
        let cx = Cx::new(now, "bolero", &services).declaring::<C::Context>().ok()?;
        Some(check_aggregate_step_catching::<A, C>(state, &command, &cx).map(|_| ()))
    }
}

macro_rules! tuple_bolero_commands {
    ($($l:ident),+) => {
        impl<A: Aggregate, $($l: BoleroCommands<A>),+> BoleroCommands<A> for ($($l,)+) {
            const COUNT: usize = 0 $(+ $l::COUNT)+;

            fn check_at<D: Driver>(
                mut index: usize,
                state: &A::State,
                now: Timestamp,
                driver: &mut D,
            ) -> Option<Result<(), StepViolation>> {
                $(
                    if index < $l::COUNT {
                        return $l::check_at(index, state, now, driver);
                    }
                    index -= $l::COUNT;
                )+
                let _ = index;
                Some(Ok(()))
            }
        }
    };
}

tuple_bolero_commands!(L1, L2);
tuple_bolero_commands!(L1, L2, L3);
tuple_bolero_commands!(L1, L2, L3, L4);
tuple_bolero_commands!(L1, L2, L3, L4, L5);
tuple_bolero_commands!(L1, L2, L3, L4, L5, L6);

/// A [`ValueGenerator`] that generates valid starting states of `A`, selects
/// any command listed in `A::Commands`, generates that command and its declared
/// request contexts, and runs [`check_aggregate_step_catching`].
#[derive(Debug)]
pub struct AllCommandsGenerator<A, S> {
    state: S,
    _aggregate: PhantomData<fn() -> A>,
}

impl<A, S> ValueGenerator for AllCommandsGenerator<A, S>
where
    A: Aggregate,
    A::Commands: BoleroCommands<A>,
    S: ValueGenerator<Output = A::State>,
{
    type Output = StepOutcome;

    fn generate<D: Driver>(&self, driver: &mut D) -> Option<Self::Output> {
        if let Err(violation) = check_invariants::<A>(&A::State::default()) {
            return Some(StepOutcome(Err(violation)));
        }
        let state = self.state.generate(driver)?;
        if check_invariants::<A>(&state).is_err() {
            return None;
        }
        let now = Timestamp::generate(driver)?;
        let count = A::Commands::COUNT;
        if count == 0 {
            return Some(StepOutcome(Ok(())));
        }
        let index = produce::<usize>().with().bounds(0..count).generate(driver)?;
        let result = A::Commands::check_at(index, &state, now, driver)?;
        Some(StepOutcome(result))
    }
}

/// Build a [`bolero`] generator that checks inductive single-step rules across
/// **every** command listed in `A::Commands`, using `A::State`'s
/// [`TypeGenerator`] implementation.
///
/// Adding a new command to `A::Commands` automatically includes it here (and
/// fails to compile unless the new command and its `Context` implement
/// [`TypeGenerator`]).
///
/// Works under `cargo test`, `cargo bolero test --engine libfuzzer`, and
/// `cargo bolero test --engine kani`.
#[must_use]
pub fn all_commands<A>() -> impl ValueGenerator<Output = StepOutcome>
where
    A: Aggregate,
    A::State: TypeGenerator,
    A::Commands: BoleroCommands<A>,
{
    all_commands_with::<A, _>(produce::<A::State>())
}

/// Like [`all_commands`], using a custom `state_generator` for `A::State`.
#[must_use]
pub fn all_commands_with<A, S>(state_generator: S) -> AllCommandsGenerator<A, S>
where
    A: Aggregate,
    A::Commands: BoleroCommands<A>,
    S: ValueGenerator<Output = A::State>,
{
    AllCommandsGenerator { state: state_generator, _aggregate: PhantomData }
}

/// Check one inductive step of a multi-aggregate [`Decision`] inside
/// `bolero::check!()`.
///
/// Starting states that do not satisfy every slot's aggregate invariants are
/// skipped; valid states are checked with [`check_decision_step_catching`] and
/// panic on any broken aggregate invariant, decision transition, or caught
/// panic.
///
/// # Panics
/// When `command` breaks an invariant or decision transition, or panics, from
/// valid `states`.
#[track_caller]
pub fn check_decision<D: Decision>(
    states: &DecisionStates<D>,
    command: &D::Command,
    context: &<D::Command as Command>::Context,
    now: Timestamp,
) {
    if check_decision_invariants::<D>(states).is_err() {
        return;
    }
    let services = Context::provide(context, Services::default());
    let Ok(cx) = Cx::new(now, "bolero", &services).declaring::<<D::Command as Command>::Context>()
    else {
        panic!("request context was not provided");
    };
    if let Err(violation) = check_decision_step_catching::<D>(states, command, &cx) {
        panic!("\n{violation}\n");
    }
}

/// Check one [`Rewrite`] step over `history` inside `bolero::check!()`.
///
/// # Panics
/// When the rewrite emits an unsealed event, leaves a state breaking an
/// aggregate invariant, or panics.
#[track_caller]
pub fn check_rewrite<R: Rewrite>(
    rewrite: &R,
    id: &str,
    history: &[<R::Aggregate as Aggregate>::Event],
    now: Timestamp,
) {
    if let Err(violation) = check_rewrite_step_catching(rewrite, id, history, now) {
        panic!("\n{violation}\n");
    }
}

/// Check one [`Compaction`] roll-up inside `bolero::check!()`.
///
/// States that do not satisfy `C::Aggregate`'s invariants are skipped; valid
/// states are checked for losslessness and invariants with
/// [`check_compaction_step_catching`].
///
/// # Panics
/// When the compaction is lossy, emits an unsealed event, breaks an invariant,
/// or panics.
#[track_caller]
pub fn check_compaction<C: Compaction>(
    state: &<C::Aggregate as Aggregate>::State,
    id: &str,
    version: u64,
    now: Timestamp,
) {
    if check_invariants::<C::Aggregate>(state).is_err() {
        return;
    }
    if let Err(violation) = check_compaction_step_catching::<C>(state, id, version, now) {
        panic!("\n{violation}\n");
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
