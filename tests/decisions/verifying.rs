//! `Verify` sends a decision's command like any other, and holds every
//! step a decision takes to its own rules (upstream's decision
//! `transitions`, which its search checks on each step that records).

use super::{Deposit, TransferMoney, story, transfer};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Unproved;
use alchemy_domain_test::verify::{RuleId, RuleKind, Standing};

#[test]
fn verify_runs_a_decisions_command_like_any_other() {
    // Each account's rule holds of what decisions record on it, and the
    // transfer's own rule of each transfer.
    let report = Verify::new(&story())
        .commands([
            act(Deposit {
                account: "a".into(),
                amount: 10,
            }),
            act(transfer(10)),
            act(TransferMoney {
                from: "b".into(),
                to: "a".into(),
                amount: 5,
            }),
        ])
        .run()
        .expect("the model keeps its rules");
    let conserved = (report.rules.iter())
        .find(|rule| rule.id == RuleId::new("TransferMoney", "MoneyIsConserved"))
        .expect("the transfer's rule is in the report");
    assert_eq!(conserved.kind, RuleKind::DecisionTransition);
    assert_eq!(conserved.standing, Standing::Checked);
    assert_eq!(conserved.seen, 827);
    assert!(matches!(conserved.unproved, Some(Unproved::Decision)));
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum PurseEvent {
    Paid { amount: i64 },
    Got { amount: i64 },
}

/// What a purse holds; it may go below zero.
pub struct Purse;

impl Aggregate for Purse {
    const NAME: &'static str = "Purse";
    type State = i64;
    type Event = PurseEvent;
    type Commands = ();
    fn evolve(held: i64, event: &PurseEvent, _: &Envelope<'_>) -> i64 {
        match event {
            PurseEvent::Paid { amount } => held - amount,
            PurseEvent::Got { amount } => held + amount,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct PayWithFee {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Command for PayWithFee {
    const NAME: &'static str = "PayWithFee";
    type Rejection = Never;
    type Reply = ();
}

/// Takes a fee of 1 that it gives no one: money is not conserved.
pub struct Fee;

impl Decision for Fee {
    const NAME: &'static str = "PayWithFee";
    type Command = PayWithFee;
    type Reads = (Slot<Purse>, Slot<Purse>);
    fn reads(cmd: &PayWithFee) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide((from, to): &mut Self::Reads, cmd: &PayWithFee, _: &Cx<'_>) -> Result<(), Never> {
        from.record(PurseEvent::Paid {
            amount: cmd.amount + 1,
        });
        to.record(PurseEvent::Got { amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &PayWithFee) {}
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new("MoneyIsConserved", |step| {
            let total = |(from, to): &Self::Reads| from.state() + to.state();
            total(step.after()) == total(step.before())
        })]
    }
}

#[test]
fn a_story_holds_no_step_to_a_decisions_rule() {
    // As upstream's: nothing runs a decision's `transitions` as a command arrives.
    let model = Model::builder("Fees")
        .aggregate::<Purse>()
        .decision::<Fee>()
        .build()
        .unwrap();
    Story::new(model)
        .scenario()
        .when(PayWithFee {
            from: "a".into(),
            to: "b".into(),
            amount: 1,
        })
        .then(&Purse::at("a"), [PurseEvent::Paid { amount: 2 }])
        .then(&Purse::at("b"), [PurseEvent::Got { amount: 1 }])
        .check();
}

#[test]
fn a_step_that_breaks_a_decisions_rule_is_found_with_its_story() {
    let model = Model::builder("Fees")
        .aggregate::<Purse>()
        .decision::<Fee>()
        .build()
        .unwrap();
    let failed = Verify::new(&Story::new(model))
        .commands([act(PayWithFee {
            from: "a".into(),
            to: "b".into(),
            amount: 1,
        })])
        .run()
        .expect_err("a fee is not conserved");
    assert!(
        failed.message.starts_with(
            "PayWithFee.MoneyIsConserved (transition) is broken: PayWithFee { from: \"a\", to: \"b\", amount: 1 } went from Purse/a 0, Purse/b 0 to Purse/a -2, Purse/b 1"
        ),
        "{}",
        failed.message
    );
}
