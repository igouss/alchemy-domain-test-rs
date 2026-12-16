//! Single-step checkers for decisions, rewrites, and compactions.

use super::{StepViolation, check_invariants, panic_message};
use crate::decision::{
    Decision, DecisionStates, check_decision_invariants_inner, check_decision_step_inner,
};
use crate::message::value::code;
use crate::rewrite::{Compaction, Rewrite};
use crate::verify::{RuleId, RuleKind};
use crate::{Aggregate, Block, Command, Cx, Envelope, Message, Timestamp};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Check every aggregate's invariants on the starting `states` of a
/// [`Decision`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns the first [`StepViolation`] whose aggregate invariant returns
/// `false`.
pub fn check_decision_invariants<D: Decision>(
    states: &DecisionStates<D>,
) -> Result<(), StepViolation> {
    check_decision_invariants_inner::<D>(states)
}

/// Run one multi-aggregate [`Decision`] against `states`, fold any recorded
/// events onto each aggregate slot, and check every aggregate's invariants and
/// every decision transition in `D::transitions()`.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns a [`StepViolation`] for the first unsealed event, broken aggregate
/// invariant, or broken decision transition, with a `Story`-style snippet.
pub fn check_decision_step<D: Decision>(
    states: &DecisionStates<D>,
    command: &D::Command,
    cx: &Cx<'_, <D::Command as Command>::Context>,
) -> Result<Option<DecisionStates<D>>, StepViolation> {
    check_decision_step_inner::<D>(states, command, cx)
}

/// Like [`check_decision_step`], but also catches panics and returns them as a
/// [`StepViolation`] with [`RuleKind::NeverDies`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns a [`StepViolation`] for any unsealed event, broken invariant, broken
/// decision transition, or caught panic.
pub fn check_decision_step_catching<D: Decision>(
    states: &DecisionStates<D>,
    command: &D::Command,
    cx: &Cx<'_, <D::Command as Command>::Context>,
) -> Result<Option<DecisionStates<D>>, StepViolation> {
    match catch_unwind(AssertUnwindSafe(|| check_decision_step::<D>(states, command, cx))) {
        Ok(result) => result,
        Err(payload) => {
            let msg = panic_message(&*payload);
            let decision_name = <D::Command as Block>::NAME;
            let story = format!(
                "Story::new()\n    .clock(\"{}\")\n    // from {states:?}\n    .when({})\n    // panicked: {msg}",
                cx.now(),
                code(command),
            );
            Err(StepViolation::new(
                RuleId::new(decision_name, "NeverDies"),
                RuleKind::NeverDies,
                format!("{} panicked: {msg}", code(command)),
                Some(story),
            ))
        }
    }
}

/// Run a [`Rewrite`] over an aggregate instance's stored `history`, refold the
/// rewritten events with `A::evolve` (preserving original sequence numbers),
/// and check every invariant of `R::Aggregate` on the resulting state.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns a [`StepViolation`] for an unsealed replacement event or a broken
/// aggregate invariant, with a `Story`-style counterexample snippet.
pub fn check_rewrite_step<R: Rewrite>(
    rewrite: &R,
    id: &str,
    history: &[<R::Aggregate as Aggregate>::Event],
    now: Timestamp,
) -> Result<<R::Aggregate as Aggregate>::State, StepViolation> {
    type A<R> = <R as Rewrite>::Aggregate;
    let stream = format!("{}/{id}", <A<R> as Block>::NAME);
    let story = |outcome: &str| {
        format!(
            "Story::new()\n    .clock(\"{now}\")\n    // given {stream} ({} events)\n    .rewrite(&{}::at({id:?}), {})\n    // {outcome}",
            history.len(),
            <A<R> as Block>::NAME,
            code(rewrite),
        )
    };
    if R::DELETES {
        let after = <A<R> as Aggregate>::State::default();
        if let Err(violation) = check_invariants::<A<R>>(&after) {
            return Err(violation.with_story(story(&format!("-> {}", code(&after)))));
        }
        return Ok(after);
    }
    let mut after = <A<R> as Aggregate>::State::default();
    for (index, event) in history.iter().enumerate() {
        let seq = u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1);
        let envelope = Envelope::new(id, &stream, seq, now, "rewrite", "rewrite");
        let changes = R::CHANGES.tags().is_none_or(|mut tags| tags.any(|tag| tag == event.tag()));
        let rewritten = if changes { rewrite.event(event, &envelope) } else { Some(event.clone()) };
        if let Some(next_event) = rewritten {
            if let Some(subject) = next_event.unsealed() {
                let outcome = format!("unsealed event {} for {subject}", next_event.tag());
                return Err(StepViolation::new(
                    RuleId::new(R::NAME, "Unsealed"),
                    RuleKind::Settles,
                    format!(
                        "event {} holds a value for {subject} that was never sealed",
                        next_event.tag()
                    ),
                    Some(story(&outcome)),
                ));
            }
            after = <A<R> as Aggregate>::evolve(after, &next_event, &envelope);
        }
    }
    if let Err(violation) = check_invariants::<A<R>>(&after) {
        return Err(violation.with_story(story(&format!("-> {}", code(&after)))));
    }
    Ok(after)
}

/// Like [`check_rewrite_step`], but also catches panics and returns them as a
/// [`StepViolation`] with [`RuleKind::NeverDies`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns a [`StepViolation`] for any unsealed event, broken invariant, or
/// caught panic.
pub fn check_rewrite_step_catching<R: Rewrite>(
    rewrite: &R,
    id: &str,
    history: &[<R::Aggregate as Aggregate>::Event],
    now: Timestamp,
) -> Result<<R::Aggregate as Aggregate>::State, StepViolation> {
    match catch_unwind(AssertUnwindSafe(|| check_rewrite_step::<R>(rewrite, id, history, now))) {
        Ok(result) => result,
        Err(payload) => {
            let msg = panic_message(&*payload);
            let agg_name = <<R as Rewrite>::Aggregate as Block>::NAME;
            let story = format!(
                "Story::new()\n    .clock(\"{now}\")\n    // given {agg_name}/{id} ({} events)\n    .rewrite(&{agg_name}::at({id:?}), {})\n    // panicked: {msg}",
                history.len(),
                code(rewrite),
            );
            Err(StepViolation::new(
                RuleId::new(R::NAME, "NeverDies"),
                RuleKind::NeverDies,
                format!("{} panicked: {msg}", code(rewrite)),
                Some(story),
            ))
        }
    }
}

/// Run a [`Compaction`] roll-up on `state`, refold the resulting roll-up events
/// from `A::State::default()`, and verify that the compaction is lossless
/// (`after == *state`), emits no unsealed [`Sealed`](crate::vault::Sealed)
/// values, and keeps every invariant of `C::Aggregate`.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns a [`StepViolation`] if any roll-up event is unsealed, if refolding
/// the roll-up changes the state, or if the refolded state breaks an aggregate
/// invariant.
pub fn check_compaction_step<C: Compaction>(
    state: &<C::Aggregate as Aggregate>::State,
    id: &str,
    version: u64,
    now: Timestamp,
) -> Result<Vec<<C::Aggregate as Aggregate>::Event>, StepViolation> {
    type A<C> = <C as Compaction>::Aggregate;
    let stream = format!("{}/{id}", <A<C> as Block>::NAME);
    let story = |outcome: &str| {
        format!(
            "Story::new()\n    .clock(\"{now}\")\n    // from {} (version {version})\n    .compact(&{}::at({id:?}), {})\n    // {outcome}",
            code(state),
            <A<C> as Block>::NAME,
            C::NAME,
        )
    };
    let events = C::rollup(state, id, version);
    let mut after = <A<C> as Aggregate>::State::default();
    for (index, event) in events.iter().enumerate() {
        if let Some(subject) = event.unsealed() {
            let outcome = format!("unsealed event {} for {subject}", event.tag());
            return Err(StepViolation::new(
                RuleId::new(C::NAME, "Unsealed"),
                RuleKind::Settles,
                format!("event {} holds a value for {subject} that was never sealed", event.tag()),
                Some(story(&outcome)),
            ));
        }
        let seq =
            version.saturating_add(u64::try_from(index).unwrap_or(u64::MAX)).saturating_add(1);
        let envelope = Envelope::new(id, &stream, seq, now, "compact", "compact");
        after = <A<C> as Aggregate>::evolve(after, event, &envelope);
    }
    if after != *state {
        let outcome = format!("lossy rollup: {} != {}", code(&after), code(state));
        return Err(StepViolation::new(
            RuleId::new(C::NAME, "Lossless"),
            RuleKind::Invariant,
            format!(
                "compaction {} changed state from {} to {}",
                C::NAME,
                code(state),
                code(&after)
            ),
            Some(story(&outcome)),
        ));
    }
    if let Err(violation) = check_invariants::<A<C>>(&after) {
        return Err(violation.with_story(story(&format!("-> {}", code(&after)))));
    }
    Ok(events)
}

/// Like [`check_compaction_step`], but also catches panics and returns them as
/// a [`StepViolation`] with [`RuleKind::NeverDies`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns a [`StepViolation`] for any unsealed event, lossy roll-up, broken
/// invariant, or caught panic.
pub fn check_compaction_step_catching<C: Compaction>(
    state: &<C::Aggregate as Aggregate>::State,
    id: &str,
    version: u64,
    now: Timestamp,
) -> Result<Vec<<C::Aggregate as Aggregate>::Event>, StepViolation> {
    match catch_unwind(AssertUnwindSafe(|| check_compaction_step::<C>(state, id, version, now))) {
        Ok(result) => result,
        Err(payload) => {
            let msg = panic_message(&*payload);
            let agg_name = <<C as Compaction>::Aggregate as Block>::NAME;
            let story = format!(
                "Story::new()\n    .clock(\"{now}\")\n    // from {} (version {version})\n    .compact(&{agg_name}::at({id:?}), {})\n    // panicked: {msg}",
                code(state),
                C::NAME,
            );
            Err(StepViolation::new(
                RuleId::new(C::NAME, "NeverDies"),
                RuleKind::NeverDies,
                format!("compaction {} panicked: {msg}", C::NAME),
                Some(story),
            ))
        }
    }
}
