//! Mirrors the tests of `test/Verify.test.ts` that prove an aggregate: one
//! call proves and searches, and a rule that is true and not proved says
//! which state the proof started from. Its other tests are in
//! `tests/upstream/verify.rs`.

use super::{count_and_clear, counters, rule};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::prove::Verdict;
use alchemy_domain_test::verify::Unproved;
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, DefinitionError, Envelope, Handles, InMemory, Int, Invariant,
    Message, Model, Str, Symbolic, Verify, act, story,
};
use std::convert::Infallible;

/// Mirrors "an aggregate is proved and searched in one call".
#[test]
#[story]
fn an_aggregate_is_proved_and_searched_in_one_call() {
    let not = Verify::new(&counters().unwrap())
        .commands(count_and_clear())
        .provide(super::Operator { admin: false })
        .prove(Prove::new(super::Counter))
        .run()
        .expect_err("Clear takes the count down");
    // Counting past the largest `i64` dies, where upstream's integers have no largest.
    assert_snapshot!("an_aggregate_is_proved_and_searched_in_one_call", not.message());
}

// ------------------------------------------------------------ money reserved, then captured (test/fixtures/Escrow.aggregate.ts)

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct Hold {
    pub(crate) balance: Int,
    pub(crate) reserved: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum EscrowEvent {
    Paid { amount: Int },
    Reserved { amount: Int },
    Captured,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct NotEnough;

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Pay {
    pub(crate) id: Str,
    /// Upstream's `Cents`.
    #[symbolic(range = 1..=i64::MAX)]
    pub(crate) amount: Int,
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = NotEnough)]
pub(crate) struct Reserve {
    pub(crate) id: Str,
    /// Upstream's `Cents`.
    #[symbolic(range = 1..=i64::MAX)]
    pub(crate) amount: Int,
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Capture {
    pub(crate) id: Str,
}

fn evolve(hold: &Hold, event: &EscrowEvent) -> Hold {
    match event {
        EscrowEvent::Paid { amount } => Hold { balance: hold.balance + *amount, ..*hold },
        EscrowEvent::Reserved { amount } => Hold { reserved: hold.reserved + *amount, ..*hold },
        EscrowEvent::Captured => {
            Hold { balance: hold.balance - hold.reserved, reserved: Int::new(0) }
        }
    }
}

/// One escrow aggregate per name: `Escrow`, and `Covered`, which says the
/// rule that was true all along.
macro_rules! escrow {
    ($aggregate:ident, $($rule:expr),+) => {
        #[derive(Block)]
        pub(crate) struct $aggregate;

        impl Aggregate for $aggregate {
            type State = Hold;
            type Event = EscrowEvent;
            type Commands = (Pay, Reserve, Capture);
            fn evolve(hold: Hold, event: &EscrowEvent, _: &Envelope<'_>) -> Hold {
                evolve(&hold, event)
            }
            fn invariants() -> Vec<Invariant<Hold>> {
                vec![$($rule),+]
            }
        }

        impl Handles<Pay> for $aggregate {
            fn target(command: &Pay) -> String {
                command.id.to_string()
            }
            fn decide(_: &Hold, command: &Pay, _: &Cx<'_>) -> Result<Vec<EscrowEvent>, Infallible> {
                Ok(vec![EscrowEvent::Paid {
                    amount: command.amount,
                }])
            }
            fn reply(_: &Hold, _: &Pay) {}
        }

        impl Handles<Reserve> for $aggregate {
            fn target(command: &Reserve) -> String {
                command.id.to_string()
            }
            fn decide(hold: &Hold, command: &Reserve, _: &Cx<'_>) -> Result<Vec<EscrowEvent>, NotEnough> {
                if hold.reserved + command.amount > hold.balance {
                    return Err(NotEnough);
                }
                Ok(vec![EscrowEvent::Reserved {
                    amount: command.amount,
                }])
            }
            fn reply(_: &Hold, _: &Reserve) {}
        }

        impl Handles<Capture> for $aggregate {
            fn target(command: &Capture) -> String {
                command.id.to_string()
            }
            fn decide(hold: &Hold, _: &Capture, _: &Cx<'_>) -> Result<Vec<EscrowEvent>, Infallible> {
                Ok(if hold.reserved == 0 {
                    Vec::new()
                } else {
                    vec![EscrowEvent::Captured]
                })
            }
            fn reply(_: &Hold, _: &Capture) {}
        }
    };
}

// Money is reserved, then captured. `Reserve` checks there is enough, so the
// balance never goes below zero. That is true and not provable as written:
// nothing says the reserved amount is covered, so the prover starts
// `Capture` from a balance of nothing with money reserved.
escrow!(Escrow, Invariant::new("NeverOverdrawn", rule!(|hold| hold.balance >= 0)));

// The same aggregate, with the rule that was true all along written down.
escrow!(
    Covered,
    Invariant::new("NeverOverdrawn", rule!(|hold| hold.balance >= 0)),
    Invariant::new(
        "ReservedIsCovered",
        rule!(|hold| { hold.reserved >= 0 && hold.reserved <= hold.balance })
    )
);

#[story]
fn escrow<A: Aggregate<Commands = (Pay, Reserve, Capture)>>(
    escrow: A,
) -> Result<Verify, DefinitionError> {
    let model = InMemory::new(Model::builder("Escrows").aggregate(escrow).build()?);
    Ok(Verify::new(&model).commands([
        act(Pay { id: "e-1", amount: 10 }),
        act(Reserve { id: "e-1", amount: 5 }),
        act(Capture { id: "e-1" }),
    ]))
}

/// Mirrors "a rule that is true and not proved says which state the proof
/// started from".
#[test]
#[story]
fn a_rule_true_and_not_proved_says_which_state_the_proof_started_from() {
    let report =
        escrow(Escrow).unwrap().prove(Prove::new(Escrow)).run().expect("no sequence overdraws");
    let overdrawn = rule(&report, &RuleId::new("Escrow", "NeverOverdrawn"));
    assert_eq!(overdrawn.standing(), Standing::Checked);
    let Some(Unproved::Verdict { command: "Capture", verdict: Verdict::Violated(found) }) =
        &overdrawn.unproved()
    else {
        panic!("{report}")
    };
    // Upstream's solver starts from { balance: 0, reserved: 1 }; z3 here picks these.
    assert_eq!(found.state, "Hold { balance: 37, reserved: 54 }");
    // `Int` arithmetic is checked: each command dies past the largest `i64`.
    assert_snapshot!(
        "a_rule_true_and_not_proved_says_which_state_the_proof_started_from",
        report.to_string()
    );
    // With the rule that rules that state out written down, both are proved.
    let covered =
        escrow(Covered).unwrap().prove(Prove::new(Covered)).run().expect("the escrow is covered");
    let standings: Vec<_> = (covered.rules().iter())
        .map(|rule| (rule.id().unwrap().to_string(), rule.standing()))
        .collect();
    assert_eq!(
        standings,
        [
            ("Covered.NeverOverdrawn".to_string(), Standing::Proved),
            ("Covered.ReservedIsCovered".to_string(), Standing::Proved),
        ]
    );
}
