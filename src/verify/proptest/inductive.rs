//! Inductive single-step `proptest` runners for aggregates, decisions,
//! rewrites, and compactions.

use super::default_config;
use crate::context::Context;
use crate::decision::{Decision, DecisionStates};
use crate::model::Services;
use crate::rewrite::{Compaction, Rewrite};
use crate::verify::{
    StepViolation, check_aggregate_step_catching, check_compaction_step_catching,
    check_decision_invariants, check_decision_step_catching, check_invariants,
    check_rewrite_step_catching,
};
use crate::{Aggregate, Command, Cx, Handles, Timestamp};
use proptest::prelude::{Arbitrary, Strategy, any};
use proptest::test_runner::{Config, TestCaseError, TestError, TestRunner};

/// Why an inductive single-step property test failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InductiveFailure {
    /// A valid input broke an invariant, transition, or panicked.
    Violation(StepViolation),
    /// `proptest` aborted before completing (e.g. too many generated states failed invariants).
    Aborted(String),
}

impl std::fmt::Display for InductiveFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InductiveFailure::Violation(v) => write!(f, "{v}"),
            InductiveFailure::Aborted(reason) => write!(f, "proptest aborted: {reason}"),
        }
    }
}

impl std::error::Error for InductiveFailure {}

enum StepOutcome {
    Pass,
    Reject(&'static str),
    Fail(StepViolation),
}

fn run_inductive<S, F>(strategy: &S, config: &Config, check: F) -> Result<(), InductiveFailure>
where
    S: Strategy,
    F: Fn(&S::Value) -> StepOutcome,
{
    let mut runner = TestRunner::new(config.clone());
    match runner.run(strategy, |input| match check(&input) {
        StepOutcome::Pass => Ok(()),
        StepOutcome::Reject(reason) => Err(TestCaseError::reject(reason)),
        StepOutcome::Fail(violation) => Err(TestCaseError::fail(violation.to_string())),
    }) {
        Ok(()) => Ok(()),
        Err(TestError::Fail(_, minimal)) => match check(&minimal) {
            StepOutcome::Fail(violation) => Err(InductiveFailure::Violation(violation)),
            StepOutcome::Pass | StepOutcome::Reject(_) => Ok(()),
        },
        Err(TestError::Abort(reason)) => Err(InductiveFailure::Aborted(reason.to_string())),
    }
}

fn eval_aggregate_step<A, C>(
    state: &A::State,
    command: &C,
    ctx: &C::Context,
    now: Timestamp,
) -> StepOutcome
where
    A: Aggregate + Handles<C>,
    C: Command,
{
    if check_invariants::<A>(state).is_err() {
        return StepOutcome::Reject("initial state does not satisfy invariants");
    }
    let services = Context::provide(ctx, Services::default());
    let Ok(cx) = Cx::new(now, "proptest", &services).declaring::<C::Context>() else {
        return StepOutcome::Reject("request context was not provided");
    };
    match check_aggregate_step_catching::<A, C>(state, command, &cx) {
        Ok(_) => StepOutcome::Pass,
        Err(violation) => StepOutcome::Fail(violation),
    }
}

/// Run inductive single-step property tests for an aggregate command that
/// declares no request context (`Context = ()`), generating arbitrary
/// [`Timestamp`]s automatically.
///
/// Generated states that do not satisfy `A::invariants()` are rejected via
/// `proptest`'s filter mechanism; every valid state is stepped through
/// [`check_aggregate_step_catching`] and shrunk on failure (including panics
/// and arithmetic overflows).
///
/// # Errors
/// Returns [`InductiveFailure::Violation`] if any valid `(state, command)`
/// breaks an invariant, transition, or panics, or [`InductiveFailure::Aborted`]
/// if `proptest` aborts.
pub fn run_aggregate<A, C, S>(strategy: S, config: &Config) -> Result<(), InductiveFailure>
where
    A: Aggregate + Handles<C>,
    C: Command<Context = ()>,
    S: Strategy<Value = (A::State, C)>,
{
    let full = (strategy, any::<Timestamp>());
    run_inductive(&full, config, |((state, command), now)| {
        eval_aggregate_step::<A, C>(state, command, &(), *now)
    })
}

/// Like [`run_aggregate`] with [`default_config()`], panicking with the shrunk
/// `Story` counterexample on failure.
///
/// # Panics
/// When any valid `(state, command)` breaks a rule, panics, or `proptest`
/// aborts.
#[track_caller]
pub fn check_aggregate<A, C, S>(strategy: S)
where
    A: Aggregate + Handles<C>,
    C: Command<Context = ()>,
    S: Strategy<Value = (A::State, C)>,
{
    if let Err(err) = run_aggregate::<A, C, S>(strategy, &default_config()) {
        panic!("\n{err}\n");
    }
}

/// Run inductive single-step property tests for an aggregate command declaring
/// any [`Context`] (single [`RequestContext`](crate::RequestContext) or tuple),
/// generating arbitrary [`Timestamp`]s automatically.
///
/// # Errors
/// Returns [`InductiveFailure::Violation`] if any valid
/// `(state, command, context)` breaks an invariant, transition, or panics, or
/// [`InductiveFailure::Aborted`] if `proptest` aborts.
pub fn run_aggregate_with_context<A, C, S>(
    strategy: S,
    config: &Config,
) -> Result<(), InductiveFailure>
where
    A: Aggregate + Handles<C>,
    C: Command,
    S: Strategy<Value = (A::State, C, C::Context)>,
{
    let full = (strategy, any::<Timestamp>());
    run_inductive(&full, config, |((state, command, ctx), now)| {
        eval_aggregate_step::<A, C>(state, command, ctx, *now)
    })
}

/// Like [`run_aggregate_with_context`] with [`default_config()`], panicking
/// with the shrunk `Story` counterexample on failure.
///
/// # Panics
/// When any valid `(state, command, context)` breaks a rule, panics, or
/// `proptest` aborts.
#[track_caller]
pub fn check_aggregate_with_context<A, C, S>(strategy: S)
where
    A: Aggregate + Handles<C>,
    C: Command,
    S: Strategy<Value = (A::State, C, C::Context)>,
{
    if let Err(err) = run_aggregate_with_context::<A, C, S>(strategy, &default_config()) {
        panic!("\n{err}\n");
    }
}

fn run_one_command<A, C, S>(state_strategy: &S, config: &Config) -> Result<(), InductiveFailure>
where
    A: Aggregate + Handles<C>,
    C: Command + Arbitrary,
    C::Context: Arbitrary,
    S: Strategy<Value = A::State>,
{
    let strategy = (state_strategy, any::<C>(), any::<C::Context>(), any::<Timestamp>());
    run_inductive(&strategy, config, |(state, command, ctx, now)| {
        eval_aggregate_step::<A, C>(state, command, ctx, *now)
    })
}

/// A list of commands an aggregate handles whose commands and declared request
/// contexts all implement [`Arbitrary`], allowing [`run_all_commands`] and
/// [`check_all_commands`] to test every command listed in
/// [`Aggregate::Commands`] at compile time.
///
/// Implemented for `()`, any single command `C` with `C: Arbitrary` and
/// `C::Context: Arbitrary`, and tuples of up to six command lists (nest tuples
/// for more), mirroring [`Aggregate::Commands`].
pub trait ProptestCommands<A: Aggregate>: 'static {
    /// Run inductive single-step property tests for every command in `Self`.
    ///
    /// # Errors
    /// Returns the first [`InductiveFailure`] found across the commands in
    /// `Self`.
    fn run_all<S>(state_strategy: &S, config: &Config) -> Result<(), InductiveFailure>
    where
        S: Strategy<Value = A::State>;
}

impl<A: Aggregate> ProptestCommands<A> for () {
    fn run_all<S>(_: &S, _: &Config) -> Result<(), InductiveFailure>
    where
        S: Strategy<Value = A::State>,
    {
        Ok(())
    }
}

impl<A, C> ProptestCommands<A> for C
where
    A: Aggregate + Handles<C>,
    C: Command + Arbitrary,
    C::Context: Arbitrary,
{
    fn run_all<S>(state_strategy: &S, config: &Config) -> Result<(), InductiveFailure>
    where
        S: Strategy<Value = A::State>,
    {
        run_one_command::<A, C, S>(state_strategy, config)
    }
}

macro_rules! tuple_proptest_commands {
    ($($l:ident),+) => {
        impl<A: Aggregate, $($l: ProptestCommands<A>),+> ProptestCommands<A> for ($($l,)+) {
            fn run_all<S>(state_strategy: &S, config: &Config) -> Result<(), InductiveFailure>
            where
                S: Strategy<Value = A::State>,
            {
                $($l::run_all(state_strategy, config)?;)+
                Ok(())
            }
        }
    };
}

tuple_proptest_commands!(L1, L2);
tuple_proptest_commands!(L1, L2, L3);
tuple_proptest_commands!(L1, L2, L3, L4);
tuple_proptest_commands!(L1, L2, L3, L4, L5);
tuple_proptest_commands!(L1, L2, L3, L4, L5, L6);

/// Run inductive property tests for **every** command listed in
/// `A::Commands`: first verifies the base case (`A::State::default()` satisfies
/// `A::invariants()`), then tests every command from states generated by
/// `state_strategy`.
///
/// Adding a new command to `A::Commands` automatically includes it here (and
/// fails to compile unless the new command and its `Context` implement
/// [`Arbitrary`]).
///
/// # Errors
/// Returns the first [`InductiveFailure`] found on `A::State::default()` or
/// across `A::Commands`.
pub fn run_all_commands<A, S>(state_strategy: S, config: &Config) -> Result<(), InductiveFailure>
where
    A: Aggregate,
    A::Commands: ProptestCommands<A>,
    S: Strategy<Value = A::State>,
{
    if let Err(violation) = check_invariants::<A>(&A::State::default()) {
        return Err(InductiveFailure::Violation(violation));
    }
    A::Commands::run_all(&state_strategy, config)
}

/// Like [`run_all_commands`] with [`default_config()`], panicking with the
/// shrunk `Story` counterexample on failure.
///
/// # Panics
/// When any command in `A::Commands` breaks a rule, panics, or `proptest`
/// aborts.
#[track_caller]
pub fn check_all_commands<A, S>(state_strategy: S)
where
    A: Aggregate,
    A::Commands: ProptestCommands<A>,
    S: Strategy<Value = A::State>,
{
    if let Err(err) = run_all_commands::<A, S>(state_strategy, &default_config()) {
        panic!("\n{err}\n");
    }
}

/// Like [`run_all_commands`], using `A::State`'s own [`Arbitrary`]
/// implementation to generate starting states.
///
/// # Errors
/// Returns the first [`InductiveFailure`] found across `A::Commands`.
pub fn run_all_commands_arbitrary<A>(config: &Config) -> Result<(), InductiveFailure>
where
    A: Aggregate,
    A::State: Arbitrary,
    A::Commands: ProptestCommands<A>,
{
    run_all_commands::<A, _>(any::<A::State>(), config)
}

/// Like [`run_all_commands_arbitrary`] with [`default_config()`], panicking
/// with the shrunk `Story` counterexample on failure.
///
/// # Panics
/// When any command in `A::Commands` breaks a rule, panics, or `proptest`
/// aborts.
#[track_caller]
pub fn check_all_commands_arbitrary<A>()
where
    A: Aggregate,
    A::State: Arbitrary,
    A::Commands: ProptestCommands<A>,
{
    if let Err(err) = run_all_commands_arbitrary::<A>(&default_config()) {
        panic!("\n{err}\n");
    }
}

/// Run inductive single-step property tests for a multi-aggregate [`Decision`],
/// generating arbitrary [`Timestamp`]s automatically.
///
/// Starting states that do not satisfy every slot's aggregate invariants are
/// rejected via `proptest`'s filter mechanism; valid states are stepped through
/// [`check_decision_step_catching`] and shrunk on failure.
///
/// # Errors
/// Returns [`InductiveFailure::Violation`] if any valid step breaks an
/// aggregate invariant, decision transition, or panics, or
/// [`InductiveFailure::Aborted`] if `proptest` aborts.
pub fn run_decision<D, S>(strategy: S, config: &Config) -> Result<(), InductiveFailure>
where
    D: Decision,
    S: Strategy<Value = (DecisionStates<D>, D::Command, <D::Command as Command>::Context)>,
{
    let full = (strategy, any::<Timestamp>());
    run_inductive(&full, config, |((states, command, ctx), now)| {
        if check_decision_invariants::<D>(states).is_err() {
            return StepOutcome::Reject("initial states do not satisfy invariants");
        }
        let services = Context::provide(ctx, Services::default());
        let Ok(cx) =
            Cx::new(*now, "proptest", &services).declaring::<<D::Command as Command>::Context>()
        else {
            return StepOutcome::Reject("request context was not provided");
        };
        match check_decision_step_catching::<D>(states, command, &cx) {
            Ok(_) => StepOutcome::Pass,
            Err(violation) => StepOutcome::Fail(violation),
        }
    })
}

/// Like [`run_decision`] with [`default_config()`], panicking with the shrunk
/// `Story` counterexample on failure.
///
/// # Panics
/// When any valid decision step breaks a rule, panics, or `proptest` aborts.
#[track_caller]
pub fn check_decision<D, S>(strategy: S)
where
    D: Decision,
    S: Strategy<Value = (DecisionStates<D>, D::Command, <D::Command as Command>::Context)>,
{
    if let Err(err) = run_decision::<D, S>(strategy, &default_config()) {
        panic!("\n{err}\n");
    }
}

/// Run single-step property tests for a [`Rewrite`] over generated
/// `(rewrite, history)` pairs, shrinking any failing rewrite to a minimal
/// [`StepViolation`].
///
/// # Errors
/// Returns [`InductiveFailure::Violation`] if any rewrite emits an unsealed
/// event, breaks an aggregate invariant, or panics, or
/// [`InductiveFailure::Aborted`] if `proptest` aborts.
pub fn run_rewrite<R, S>(strategy: S, config: &Config) -> Result<(), InductiveFailure>
where
    R: Rewrite,
    S: Strategy<Value = (R, Vec<<R::Aggregate as Aggregate>::Event>)>,
{
    let full = (strategy, any::<Timestamp>());
    run_inductive(&full, config, |((rewrite, history), now)| {
        match check_rewrite_step_catching(rewrite, "id-1", history, *now) {
            Ok(_) => StepOutcome::Pass,
            Err(violation) => StepOutcome::Fail(violation),
        }
    })
}

/// Like [`run_rewrite`] with [`default_config()`], panicking with the shrunk
/// violation on failure.
///
/// # Panics
/// When any rewrite breaks a rule, panics, or `proptest` aborts.
#[track_caller]
pub fn check_rewrite<R, S>(strategy: S)
where
    R: Rewrite,
    S: Strategy<Value = (R, Vec<<R::Aggregate as Aggregate>::Event>)>,
{
    if let Err(err) = run_rewrite::<R, S>(strategy, &default_config()) {
        panic!("\n{err}\n");
    }
}

/// Run single-step losslessness and invariant property tests for a
/// [`Compaction`] over generated `C::Aggregate::State` values.
///
/// Generated states that do not satisfy `C::Aggregate`'s invariants are
/// rejected; valid states are checked with [`check_compaction_step_catching`]
/// across arbitrary versions and timestamps and shrunk on failure.
///
/// # Errors
/// Returns [`InductiveFailure::Violation`] if any compaction is lossy, emits an
/// unsealed event, breaks an invariant, or panics, or
/// [`InductiveFailure::Aborted`] if `proptest` aborts.
pub fn run_compaction<C, S>(state_strategy: S, config: &Config) -> Result<(), InductiveFailure>
where
    C: Compaction,
    S: Strategy<Value = <C::Aggregate as Aggregate>::State>,
{
    let full = (state_strategy, 0u64..=1_000, any::<Timestamp>());
    run_inductive(&full, config, |(state, version, now)| {
        if check_invariants::<C::Aggregate>(state).is_err() {
            return StepOutcome::Reject("initial state does not satisfy invariants");
        }
        match check_compaction_step_catching::<C>(state, "id-1", *version, *now) {
            Ok(_) => StepOutcome::Pass,
            Err(violation) => StepOutcome::Fail(violation),
        }
    })
}

/// Like [`run_compaction`] with [`default_config()`], panicking with the shrunk
/// violation on failure.
///
/// # Panics
/// When any compaction is lossy, emits an unsealed event, breaks an invariant,
/// panics, or `proptest` aborts.
#[track_caller]
pub fn check_compaction<C, S>(state_strategy: S)
where
    C: Compaction,
    S: Strategy<Value = <C::Aggregate as Aggregate>::State>,
{
    if let Err(err) = run_compaction::<C, S>(state_strategy, &default_config()) {
        panic!("\n{err}\n");
    }
}
