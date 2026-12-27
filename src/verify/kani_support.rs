//! Formal verification support for [Kani](https://model-checking.github.io/kani/)
//! (`#[cfg(kani)]`).
//!
//! When compiled under `cargo kani` (or `cargo bolero test --engine kani`),
//! this module provides `kani::Arbitrary` implementations for framework value
//! types and inductive proof helpers that verify an aggregate's invariants,
//! transitions, and panic/overflow freedom over **every** reachable state and
//! command in `Aggregate::Commands`.
//!
//! Zero cost outside `cfg(kani)`: nothing in this module is compiled during
//! ordinary builds or `cargo test`.

use super::{
    check_aggregate_step, check_compaction_step, check_decision_invariants, check_decision_step,
    check_invariants, check_rewrite_step,
};
use crate::context::Context;
use crate::decision::{Decision, DecisionStates};
use crate::model::Services;
use crate::rewrite::{Compaction, Rewrite};
use crate::vault::Sealed;
use crate::{Aggregate, Command, Cx, Handles, Redacted, Timestamp};

impl kani::Arbitrary for Timestamp {
    fn any() -> Self {
        let millis: i64 = kani::any();
        kani::assume((Timestamp::MIN.millis()..=Timestamp::MAX.millis()).contains(&millis));
        Timestamp::from_millis(millis)
    }
}

impl<T: kani::Arbitrary> kani::Arbitrary for Redacted<T> {
    fn any() -> Self {
        Redacted::new(T::any())
    }
}

impl<T: kani::Arbitrary> kani::Arbitrary for Sealed<T> {
    fn any() -> Self {
        Sealed::in_test("kani-subject", T::any())
    }
}

/// Prove one inductive step of `A` for a single command `C` and its declared
/// request context `C::Context`.
///
/// Assumes `state` satisfies `A::invariants()`, runs [`check_aggregate_step`]
/// (letting Kani also verify panic and arithmetic-overflow freedom natively),
/// and asserts that no invariant or transition is broken.
pub fn prove_step<A, C>(state: &A::State, command: &C, context: &C::Context, now: Timestamp)
where
    A: Aggregate + Handles<C>,
    C: Command,
{
    kani::assume(check_invariants::<A>(state).is_ok());
    let services = Context::provide(context, Services::default());
    let Ok(cx) = Cx::new(now, "kani", &services).declaring::<C::Context>() else {
        panic!("request context was not provided");
    };
    if let Err(violation) = check_aggregate_step::<A, C>(state, command, &cx) {
        panic!("{violation}");
    }
}

/// A list of commands an aggregate handles whose commands and declared request
/// contexts all implement `kani::Arbitrary`, allowing [`prove_all_commands`] to
/// prove every command listed in [`Aggregate::Commands`] at compile time.
pub trait KaniCommands<A: Aggregate>: 'static {
    /// Prove every command in `Self` from `state` at `now`.
    fn prove_all(state: &A::State, now: Timestamp);
}

impl<A: Aggregate> KaniCommands<A> for () {
    fn prove_all(_: &A::State, _: Timestamp) {}
}

impl<A, C> KaniCommands<A> for C
where
    A: Aggregate + Handles<C>,
    C: Command + kani::Arbitrary,
    C::Context: kani::Arbitrary,
{
    fn prove_all(state: &A::State, now: Timestamp) {
        let command: C = kani::any();
        let context: C::Context = kani::any();
        prove_step::<A, C>(state, &command, &context, now);
    }
}

macro_rules! tuple_kani_commands {
    ($($l:ident),+) => {
        impl<A: Aggregate, $($l: KaniCommands<A>),+> KaniCommands<A> for ($($l,)+) {
            fn prove_all(state: &A::State, now: Timestamp) {
                $($l::prove_all(state, now);)+
            }
        }
    };
}

tuple_kani_commands!(L1, L2);
tuple_kani_commands!(L1, L2, L3);
tuple_kani_commands!(L1, L2, L3, L4);
tuple_kani_commands!(L1, L2, L3, L4, L5);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6, L7);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6, L7, L8);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9, L10);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9, L10, L11);
tuple_kani_commands!(L1, L2, L3, L4, L5, L6, L7, L8, L9, L10, L11, L12);

/// Prove inductive invariance and transition rules across **every** command
/// listed in `A::Commands`: first proves the base case (`A::State::default()`
/// satisfies `A::invariants()`), then proves every command from every state
/// satisfying `A::invariants()` and every `Timestamp`.
///
/// Adding a new command to `A::Commands` automatically includes it in the proof
/// (and fails to compile under Kani unless the command and its `Context`
/// implement `kani::Arbitrary`).
pub fn prove_all_commands<A>()
where
    A: Aggregate,
    A::State: kani::Arbitrary,
    A::Commands: KaniCommands<A>,
{
    if let Err(violation) = check_invariants::<A>(&A::State::default()) {
        panic!("initial state breaks invariant: {violation}");
    }
    let state: A::State = kani::any();
    kani::assume(check_invariants::<A>(&state).is_ok());
    let now: Timestamp = kani::any();
    A::Commands::prove_all(&state, now);
}

/// Prove one inductive step of a multi-aggregate [`Decision`].
///
/// Assumes every slot in `states` satisfies its aggregate invariants, runs
/// [`check_decision_step`] (letting Kani also verify panic and arithmetic
/// overflow freedom natively), and asserts no aggregate invariant or decision
/// transition is broken.
pub fn prove_decision<D: Decision>(
    states: &DecisionStates<D>,
    command: &D::Command,
    context: &<D::Command as Command>::Context,
    now: Timestamp,
) {
    kani::assume(check_decision_invariants::<D>(states).is_ok());
    let services = Context::provide(context, Services::default());
    let Ok(cx) = Cx::new(now, "kani", &services).declaring::<<D::Command as Command>::Context>()
    else {
        panic!("request context was not provided");
    };
    if let Err(violation) = check_decision_step::<D>(states, command, &cx) {
        panic!("{violation}");
    }
}

/// Prove one [`Rewrite`] step over `history` preserves aggregate invariants,
/// emits no unsealed events, and respects `R::CHANGES` / `R::DELETES`.
pub fn prove_rewrite<R: Rewrite>(
    rewrite: &R,
    id: &str,
    history: &[<R::Aggregate as Aggregate>::Event],
    now: Timestamp,
) {
    if let Err(violation) = check_rewrite_step(rewrite, id, history, now) {
        panic!("{violation}");
    }
}

/// Prove one [`Compaction`] roll-up is lossless (`after == *state`), emits no
/// unsealed events, and preserves `C::Aggregate`'s invariants.
pub fn prove_compaction<C: Compaction>(
    state: &<C::Aggregate as Aggregate>::State,
    id: &str,
    version: u64,
    now: Timestamp,
) {
    kani::assume(check_invariants::<C::Aggregate>(state).is_ok());
    if let Err(violation) = check_compaction_step::<C>(state, id, version, now) {
        panic!("{violation}");
    }
}
