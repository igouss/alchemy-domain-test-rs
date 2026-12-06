//! Mirrors the tests of `test/Verify.test.ts` that prove an aggregate: one
//! call proves and searches, and a rule that is true and not proved says
//! which state the proof started from. Its other tests are in
//! `tests/upstream/verify.rs`.

use super::{count_and_clear, counters, rule};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::{Unproved, Verdict};
use alchemy_domain_test::verify::{RuleId, Standing};

/// Mirrors "an aggregate is proved and searched in one call".
#[test]
fn an_aggregate_is_proved_and_searched_in_one_call() {
    let not = Verify::new(&counters())
        .commands(count_and_clear())
        .prove(Prove::<super::Counter>::new())
        .run()
        .expect_err("Clear takes the count down");
    // Counting past the largest `i64` dies, where upstream's integers have no largest.
    assert_eq!(
        not.message,
        [
            "Counter.NeverGoesDown (transition) is broken: Counter/c-1 went from CounterState { count: 1 } to CounterState { count: 0 }",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Count { id: \"c-1\", by: 1 })",
            "        .when(Clear { id: \"c-1\" })",
            "",
            "  ✓ Counter.NotNegative (invariant): proved, looked at 2421 times",
            "  ✗ Counter.NeverGoesDown (transition): broken, looked at 2421 times",
            "  ! Counter.Count dies: attempt to add with overflow, on Count { id: \"\", by: 3479878695385726976 } from CounterState { count: 7786728566154084353 }, a state the rules allow",
            "      story.scenario()",
            "          .clock(Timestamp::parse(\"1995-08-06T19:06:13.890Z\").unwrap())",
            "          // from CounterState { count: 7786728566154084353 }, a state the rules allow",
            "          .when(Count { id: \"\", by: 3479878695385726976 })  // dies: attempt to add with overflow",
            "  212 sequences run",
        ]
        .join("\n")
    );
}

// ------------------------------------------------------------ money reserved, then captured (test/fixtures/Escrow.aggregate.ts)

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct Hold {
    pub balance: Int,
    pub reserved: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum EscrowEvent {
    Paid { amount: Int },
    Reserved { amount: Int },
    Captured,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotEnough;

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Pay {
    pub id: Str,
    /// Upstream's `Cents`.
    #[symbolic(range = 1..=i64::MAX)]
    pub amount: Int,
}

impl Command for Pay {
    const NAME: &'static str = "Pay";
    type Rejection = Never;
    type Reply = ();
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Reserve {
    pub id: Str,
    /// Upstream's `Cents`.
    #[symbolic(range = 1..=i64::MAX)]
    pub amount: Int,
}

impl Command for Reserve {
    const NAME: &'static str = "Reserve";
    type Rejection = NotEnough;
    type Reply = ();
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Capture {
    pub id: Str,
}

impl Command for Capture {
    const NAME: &'static str = "Capture";
    type Rejection = Never;
    type Reply = ();
}

fn evolve(hold: &Hold, event: &EscrowEvent) -> Hold {
    match event {
        EscrowEvent::Paid { amount } => Hold {
            balance: hold.balance + *amount,
            ..*hold
        },
        EscrowEvent::Reserved { amount } => Hold {
            reserved: hold.reserved + *amount,
            ..*hold
        },
        EscrowEvent::Captured => Hold {
            balance: hold.balance - hold.reserved,
            reserved: Int::new(0),
        },
    }
}

fn never_overdrawn(hold: &Hold) -> bool {
    hold.balance >= 0
}

/// One escrow aggregate per name: `Escrow`, and `Covered`, which says the
/// rule that was true all along.
macro_rules! escrow {
    ($aggregate:ident, $($rule:expr),+) => {
        pub struct $aggregate;

        impl Aggregate for $aggregate {
            const NAME: &'static str = stringify!($aggregate);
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
            fn decide(_: &Hold, command: &Pay, _: &Cx<'_>) -> Result<Vec<EscrowEvent>, Never> {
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
            fn decide(hold: &Hold, _: &Capture, _: &Cx<'_>) -> Result<Vec<EscrowEvent>, Never> {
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
escrow!(Escrow, Invariant::new("NeverOverdrawn", never_overdrawn));

// The same aggregate, with the rule that was true all along written down.
escrow!(
    Covered,
    Invariant::new("NeverOverdrawn", never_overdrawn),
    Invariant::new("ReservedIsCovered", |hold| {
        hold.reserved >= 0 && hold.reserved <= hold.balance
    })
);

fn escrow<A: Aggregate<Commands = (Pay, Reserve, Capture)>>() -> Verify {
    let story = Story::new(Model::builder("Escrows").aggregate::<A>().build().unwrap());
    Verify::new(&story).commands([
        act(Pay {
            id: "e-1".into(),
            amount: 10.into(),
        }),
        act(Reserve {
            id: "e-1".into(),
            amount: 5.into(),
        }),
        act(Capture { id: "e-1".into() }),
    ])
}

/// Mirrors "a rule that is true and not proved says which state the proof
/// started from".
#[test]
fn a_rule_true_and_not_proved_says_which_state_the_proof_started_from() {
    let report = escrow::<Escrow>()
        .prove(Prove::<Escrow>::new())
        .run()
        .expect("no sequence overdraws");
    let overdrawn = rule(&report, &RuleId::new("Escrow", "NeverOverdrawn"));
    assert_eq!(overdrawn.standing, Standing::Checked);
    let Some(Unproved::Verdict {
        command: "Capture",
        verdict: Verdict::Violated(found),
    }) = &overdrawn.unproved
    else {
        panic!("{report}")
    };
    // Upstream's solver starts from { balance: 0, reserved: 1 }; z3 here picks these.
    assert_eq!(found.state, "Hold { balance: 37, reserved: 54 }");
    // `Int` arithmetic is checked: each command dies past the largest `i64`.
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Escrow.NeverOverdrawn (invariant): checked, looked at 2164 times",
            "      not proved: Capture { id: \"\" } breaks it from Hold { balance: 37, reserved: 54 }, a state the rules allow",
            "      No sequence that was run reaches that state. If none can, say so in an invariant, and this one is proved.",
            "      From that state, as a story:",
            "        story.scenario()",
            "            .clock(Timestamp::parse(\"1970-01-01T00:00:00.038Z\").unwrap())",
            "            // from Hold { balance: 37, reserved: 54 }, a state the rules allow",
            "            .when(Capture { id: \"\" })",
            "            .then(&Escrow::at(\"\"), [Captured])",
            "  ! Escrow.Pay dies: attempt to add with overflow, on Pay { id: \"\", amount: 7175363414506618880 } from Hold { balance: 2306130084827758593, reserved: 0 }, a state the rules allow",
            "      story.scenario()",
            "          .clock(Timestamp::parse(\"2031-07-24T17:26:00.962Z\").unwrap())",
            "          // from Hold { balance: 2306130084827758593, reserved: 0 }, a state the rules allow",
            "          .when(Pay { id: \"\", amount: 7175363414506618880 })  // dies: attempt to add with overflow",
            "  ! Escrow.Reserve dies: attempt to add with overflow, on Reserve { id: \"\", amount: 4080261262397669376 } from Hold { balance: 1814, reserved: 5215469670116622337 }, a state the rules allow",
            "      story.scenario()",
            "          .clock(Timestamp::parse(\"1970-01-15T21:47:16.117Z\").unwrap())",
            "          // from Hold { balance: 1814, reserved: 5215469670116622337 }, a state the rules allow",
            "          .when(Reserve { id: \"\", amount: 4080261262397669376 })  // dies: attempt to add with overflow",
            "  ! Escrow.Capture dies: attempt to subtract with overflow, on Capture { id: \"\" } from Hold { balance: 3221231905, reserved: -9223372034707294210 }, a state the rules allow",
            "      story.scenario()",
            "          .clock(Timestamp::parse(\"1978-01-27T14:08:02.597Z\").unwrap())",
            "          // from Hold { balance: 3221231905, reserved: -9223372034707294210 }, a state the rules allow",
            "          .when(Capture { id: \"\" })  // dies: attempt to subtract with overflow",
            "  220 sequences run",
        ]
        .join("\n")
    );
    // With the rule that rules that state out written down, both are proved.
    let covered = escrow::<Covered>()
        .prove(Prove::<Covered>::new())
        .run()
        .expect("the escrow is covered");
    let standings: Vec<_> = (covered.rules.iter())
        .map(|rule| (rule.id.to_string(), rule.standing))
        .collect();
    assert_eq!(
        standings,
        [
            ("Covered.NeverOverdrawn".to_string(), Standing::Proved),
            ("Covered.ReservedIsCovered".to_string(), Standing::Proved),
        ]
    );
}
