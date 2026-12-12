//! What the solver finds counts only when the real code, run on the
//! solver's inputs, does it too: a death, or a broken rule.

use super::Tally;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::symbolic::backend::Known;
use alchemy_domain_test::verify::prover::Verdict;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether `Flinch` died on the solver's path.
static FLINCHED: AtomicBool = AtomicBool::new(false);

#[derive(Block)]
pub(crate) struct Fragile;

impl Aggregate for Fragile {
    type State = Tally;
    type Event = Int;
    type Commands = (Crash, Flinch, Shift);
    fn evolve(_: Tally, seen: &Int, _: &Envelope<'_>) -> Tally {
        Tally { seen: *seen }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

/// Dies on every input but those that keep it in range.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Crash {
    by: Int,
}

impl Handles<Crash> for Fragile {
    fn target(_: &Crash) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, crash: &Crash, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        Ok(vec![Int::new(i64::MAX) + crash.by])
    }
    fn reply(_: &Tally, _: &Crash) {}
}

/// Dies only on a symbolic input: on the solver's path, never on a value the
/// real code is given.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Flinch {
    by: Int,
}

impl Handles<Flinch> for Fragile {
    fn target(_: &Flinch) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, flinch: &Flinch, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        if matches!(flinch.by.known(), Known::Symbolic(_)) {
            FLINCHED.store(true, Ordering::SeqCst);
            return Ok(vec![Int::new(i64::MAX) + Int::new(1)]);
        }
        Ok(vec![flinch.by])
    }
    fn reply(_: &Tally, _: &Flinch) {}
}

/// Records a negative number only on a symbolic input: the solver's path
/// breaks `NonNegative`, the real code on the same inputs keeps it.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Shift {
    by: Int,
}

impl Handles<Shift> for Fragile {
    fn target(_: &Shift) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, shift: &Shift, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        if matches!(shift.by.known(), Known::Symbolic(_)) {
            return Ok(vec![Int::new(-1)]);
        }
        Ok(vec![Int::ZERO])
    }
    fn reply(_: &Tally, _: &Shift) {}
}

#[test]
fn a_broken_rule_the_real_code_does_not_confirm_is_unconfirmed() {
    let proof = Prove::new(Fragile).run();
    let Some(Verdict::Unconfirmed(reason)) = proof.verdict("NonNegative", "Shift") else {
        panic!("{proof}")
    };
    assert_eq!(reason, "the solver found inputs, but the real code keeps the rule on them");
}

#[test]
fn a_death_the_real_code_does_not_confirm_is_not_a_death() {
    let proof = Prove::new(Fragile).run();
    let dies = |command| proof.command(command).map(|proved| proved.dies.is_some());
    assert_eq!((dies("Crash"), dies("Flinch")), (Some(true), Some(false)), "{proof}");
    assert!(FLINCHED.load(Ordering::SeqCst), "the solver's path never died");
}
