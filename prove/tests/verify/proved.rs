//! A rule proved for every command the aggregate lists is `Proved`, whoever
//! sends the command (the search, a policy, or nothing); without a prover it
//! is only checked, and a command the aggregate does not list is decided by
//! nothing.

use super::{Deposit, Ledger, LedgerEvent, LedgerState, Withdraw, ledger, moves, rule};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{RuleId, Standing};

#[test]
fn a_rule_proved_for_every_command_is_proved() {
    let report = moves()
        .prove(Prove::<Ledger>::new())
        .require_proved([RuleId::new("Ledger", "NonNegative")])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing, Standing::Proved, "{report}");
    assert!(rule.unproved.is_none());
    assert_eq!(
        report.to_string(),
        "  ✓ Ledger.NonNegative (invariant): proved, looked at 21 times\n  17 sequences run"
    );
    assert_eq!(report.proofs.len(), 1);
}

#[test]
fn without_a_prover_a_required_rule_is_only_checked() {
    let not = moves()
        .require_proved([
            RuleId::new("Ledger", "NonNegative"),
            RuleId::new("Ledger", "Nothing"),
        ])
        .run()
        .expect_err("NonNegative is only checked");
    assert_eq!(
        rule(&not.report, &RuleId::new("Ledger", "NonNegative")).standing,
        Standing::Checked
    );
    assert_eq!(
        not.message,
        [
            "Ledger.NonNegative is required to be proved, and is only checked",
            "Ledger.Nothing is required to be proved, and the model has no rule of that name",
            "",
            "  ✓ Ledger.NonNegative (invariant): checked, looked at 21 times",
            "  17 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn a_listed_command_nothing_sends_is_proved_against() {
    // The search sends only deposits: the proof decides what the aggregate
    // lists, not what a run happened to send.
    let report = Verify::new(&ledger())
        .commands([act(Deposit { amount: 50.into() })])
        .walks(5, 6)
        .prove(Prove::<Ledger>::new())
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing, Standing::Proved, "{report}");
    assert!(report.proofs[0].command("Withdraw").is_some(), "{report}");
}

/// Takes it all: `Ledger` decides it, and does not list it.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Skim;

command!(Skim);

impl Handles<Skim> for Ledger {
    fn target(_: &Skim) -> String {
        "one".to_string()
    }
    fn decide(_: &LedgerState, _: &Skim, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        Ok(vec![LedgerEvent::Moved {
            balance: Int::new(-1),
        }])
    }
    fn reply(_: &LedgerState, _: &Skim) {}
}

#[test]
fn a_command_the_aggregate_does_not_list_is_decided_by_nothing() {
    // A proof decides every command its aggregate lists; one it does not
    // list the model does not send either, so no rule is proved without it.
    let proof = Prove::<Ledger>::new().run();
    let commands: Vec<&str> = proof.commands.iter().map(|c| c.command).collect();
    assert_eq!(commands, ["Deposit", "Withdraw"]);
    assert!(proof.proved(), "{proof}");
    let not = moves()
        .commands([act(Skim)])
        .prove(Prove::<Ledger>::new())
        .run()
        .expect_err("Skim is decided by nothing in the model");
    assert_eq!(
        not.message,
        [
            "nothing in the model Bank decides Skim: list it in its aggregate's commands, or host the decision of it",
            "",
            "  ✓ Ledger.NonNegative (invariant): proved, looked at 0 times",
            "  0 sequences run",
        ]
        .join("\n")
    );
}

/// Takes one back out of every deposit: `Verify` never sends `Withdraw` itself.
#[derive(Default)]
pub struct Fee;

impl Policy for Fee {
    const NAME: &'static str = "Fee";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Ledger>();
    }
}

impl Reacts<Ledger> for Fee {
    fn reacts_to(_: &LedgerEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, _: Trigger<Ledger>) {
        let _ = cx.send(Withdraw { amount: 1.into() }).await;
    }
}

#[test]
fn a_command_only_a_policy_sends_is_proved_against_as_its_aggregate_lists_it() {
    let story = Story::new(
        Model::builder("Bank")
            .aggregate::<Ledger>()
            .policy::<Fee>()
            .build()
            .unwrap(),
    );
    let report = Verify::new(&story)
        .commands([act(Deposit { amount: 50.into() })])
        .prove(Prove::<Ledger>::new())
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing, Standing::Proved, "{report}");
}
