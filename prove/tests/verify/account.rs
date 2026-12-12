//! A rule the proof breaks from a state the search reaches is broken by the
//! command the proof found; the bank's account (`examples/bank`), whose
//! amounts are never negative, has every rule proved in the search.

use super::{Ledger, LedgerEvent, LedgerState, rule, rule_standing};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{RuleId, Standing};
use bank_domain::{Account, CurrentActor, DepositMoney, FreezeAccount, OpenAccount, WithdrawMoney};

ledger!(Overdrafts, Overdraw);

/// Takes out any amount, whatever the balance.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Overdraw {
    pub(crate) amount: Int,
}

impl Handles<Overdraw> for Overdrafts {
    fn target(_: &Overdraw) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, c: &Overdraw, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if c.amount <= 0 || c.amount > 1_000 {
            return Err("out of range");
        }
        Ok(vec![LedgerEvent::Moved { balance: s.balance - c.amount }])
    }
    fn reply(_: &LedgerState, _: &Overdraw) {}
}

#[test]
#[story]
fn a_rule_is_broken_by_the_command_its_proof_found() {
    let model = InMemory::new(Model::builder("Bank").aggregate(Overdrafts).build().unwrap());
    // The search is given only an overdraft the ledger refuses: one that
    // breaks the rule, the proof found.
    let not = Verify::new(&model)
        .commands([act(Overdraw { amount: 0 })])
        .walks(5, 6)
        .prove(Prove::new(Overdrafts))
        .run()
        .expect_err("an overdraft breaks NonNegative");
    let id = RuleId::new("Overdrafts", "NonNegative");
    assert_eq!(rule_standing(&not.report, &id), Standing::Broken, "{not}");
    assert!(
        (rule(&not.report, &id).story.iter().flatten())
            .filter_map(ScriptStep::command)
            .any(|command| command.starts_with("Overdraw")),
        "{not}"
    );
}

#[test]
#[story]
fn the_account_is_proved_in_the_search() {
    let model = InMemory::new(Model::builder("Bank").aggregate(Account).build().unwrap());
    let report = Verify::new(&model)
        .provide(CurrentActor::Customer("ann"))
        .commands([
            act(OpenAccount { account_id: "a-1", owner: "ann", tax_id: "t" }),
            act(DepositMoney { account_id: "a-1", amount: 50 }),
            act(WithdrawMoney { account_id: "a-1", amount: 30 }),
            act(FreezeAccount { account_id: "a-1", reason: "kyc" }),
        ])
        .walks(5, 6)
        .prove(Prove::new(Account))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    for id in [
        "NeverOverdrawn",
        "WithinDailyLimit",
        "AClosedAccountStaysClosed",
        "AFrozenAccountStaysFrozen",
        "MoneyLeavesOnlyByWithdrawalOrTransfer",
        "OnlyAnAgentChangesTheOwner",
    ] {
        assert_eq!(rule_standing(&report, &RuleId::new("Account", id)), Standing::Proved, "{id}");
    }
    assert!(
        report.to_string().starts_with(
            &[
                "  ✓ Account.NeverOverdrawn (invariant): proved, looked at 22 times",
                "  ✓ Account.WithinDailyLimit (invariant): proved, looked at 22 times",
                "  ✓ Account.AClosedAccountStaysClosed (transition): proved, looked at 20 times",
                "  ✓ Account.AFrozenAccountStaysFrozen (transition): proved, looked at 20 times",
                "  ✓ Account.MoneyLeavesOnlyByWithdrawalOrTransfer (transition): proved, looked at 20 times",
                "  ✓ Account.OnlyAnAgentChangesTheOwner (transition): proved, looked at 20 times",
            ]
            .join("\n")
        ),
        "{report}"
    );
    // A death is shown, and does not fail the verification by itself.
    assert!(
        report.to_string().contains("! Account.DepositMoney dies: Int addition overflowed"),
        "{report}"
    );
}
