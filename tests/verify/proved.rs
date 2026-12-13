//! A rule proved for every command the aggregate lists is `Proved`, whoever
//! sends the command (the search, a policy, or nothing); without a prover it
//! is only checked, and a command the aggregate does not list is decided by
//! nothing.

use super::unreached::Dial;
use super::{Deposit, Ledger, LedgerEvent, LedgerState, Withdraw, ledger, moves, rule};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{
    Command, Cx, Effects, Handles, InMemory, Int, Message, Model, Policy, Reacts, Symbolic,
    Trigger, Verify, act, story,
};

#[test]
fn a_rule_proved_for_every_command_is_proved() {
    let report = moves()
        .unwrap()
        .prove(Prove::new(Ledger))
        .require_proved([RuleId::new("Ledger", "NonNegative")])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing(), Standing::Proved, "{report}");
    assert!(rule.unproved().is_none());
    assert_eq!(
        report.to_string(),
        "  ✓ Ledger.NonNegative (invariant): proved, looked at 21 times\n  17 sequences run, with each event delivered twice, each reaction also run behind the others that wait"
    );
    assert_eq!(report.proofs().len(), 1);
}

#[test]
fn without_a_prover_a_required_rule_is_only_checked() {
    let not = moves()
        .unwrap()
        .require_proved([RuleId::new("Ledger", "NonNegative"), RuleId::new("Ledger", "Nothing")])
        .run()
        .expect_err("NonNegative is only checked");
    assert_eq!(
        rule(not.report(), &RuleId::new("Ledger", "NonNegative")).standing(),
        Standing::Checked
    );
    assert_snapshot!("without_a_prover_a_required_rule_is_only_checked", not.message());
}

#[test]
#[story]
fn a_listed_command_nothing_sends_is_proved_against() {
    // The search sends only deposits: the proof decides what the aggregate
    // lists, not what a run happened to send.
    let report = Verify::new(&ledger().unwrap())
        .commands([act(Deposit { amount: 50 })])
        .walks(5, 6)
        .prove(Prove::new(Ledger))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing(), Standing::Proved, "{report}");
    assert!(report.proofs()[0].command("Withdraw").is_some(), "{report}");
}

/// Takes it all: `Ledger` decides it, and does not list it.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Skim;

impl Handles<Skim> for Ledger {
    fn target(_: &Skim) -> String {
        "one".to_string()
    }
    fn decide(_: &LedgerState, _: &Skim, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        Ok(vec![LedgerEvent::Moved { balance: Int::new(-1) }])
    }
}

#[test]
fn a_command_the_aggregate_does_not_list_is_decided_by_nothing() {
    // A proof decides every command its aggregate lists; one it does not
    // list the model does not send either, so no rule is proved without it.
    let proof = Prove::new(Ledger).run();
    let commands: Vec<&str> = proof.commands().iter().map(|c| c.command).collect();
    assert_eq!(commands, ["Deposit", "Withdraw"]);
    assert!(proof.proved(), "{proof}");
    let not = moves()
        .unwrap()
        .commands([act(Skim)])
        .prove(Prove::new(Ledger))
        .run()
        .expect_err("Skim is decided by nothing in the model");
    assert_snapshot!("a_command_the_aggregate_does_not_list_is_decided_by_nothing", not.message());
}

/// Takes one back out of every deposit: `Verify` never sends `Withdraw` itself.
#[derive(Policy)]
#[policy(sources(Ledger))]
pub(crate) struct Fee;

impl Reacts<Ledger> for Fee {
    fn reacts_to(_: &LedgerEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, _: Trigger<Ledger>) {
        let _ = cx.send(Withdraw { amount: Int::new(1) }).await;
    }
}

#[test]
#[story]
fn a_command_only_a_policy_sends_is_proved_against_as_its_aggregate_lists_it() {
    let story =
        InMemory::new(Model::builder("Bank").aggregate(Ledger).policy(|_| Fee).build().unwrap());
    let report = Verify::new(&story)
        .commands([act(Deposit { amount: 50 })])
        .prove(Prove::new(Ledger))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing(), Standing::Proved, "{report}");
}

#[test]
#[story]
fn a_required_rule_no_sequence_looks_at_fails_as_not_looked_at() {
    let model = Model::builder("Bank").aggregate(Ledger).aggregate(Dial).build().unwrap();
    let not = Verify::new(&InMemory::new(model))
        .commands([
            act(Deposit { amount: 50 }),
            act(Withdraw { amount: 30 }),
            act(Withdraw { amount: 80 }),
        ])
        .walks(5, 6)
        .require_proved([RuleId::new("Dial", "InRange")])
        .run()
        .expect_err("no command given reaches Dial");
    assert_eq!(rule(not.report(), &RuleId::new("Dial", "InRange")).standing(), Standing::Unseen);
    assert_snapshot!("a_required_rule_no_sequence_looks_at_fails_as_not_looked_at", not.message());
}
