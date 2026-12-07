//! The bank example's account (`examples/bank`): the search sends the deposit
//! its proof found, and breaks `NeverOverdrawn` with it.

use super::{rule, rule_standing};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{RuleId, Standing};
use bank_domain::{Account, CurrentActor, DepositMoney, FlagAccount, OpenAccount, WithdrawMoney};

#[test]
fn the_account_is_broken_by_the_command_its_proof_found() {
    let story = Story::new(
        Model::builder("Bank")
            .aggregate::<Account>()
            .build()
            .unwrap(),
    );
    let not = Verify::new(&story)
        .commands([
            act(OpenAccount {
                account_id: "a-1".into(),
                owner: "ann".into(),
                tax_id: alchemy_domain_test::message::Redacted::new("t".into()),
            }),
            act(DepositMoney {
                account_id: "a-1".into(),
                amount: 50.into(),
            }),
            act(WithdrawMoney {
                account_id: "a-1".into(),
                amount: 30.into(),
            }),
            act(FlagAccount {
                account_id: "a-1".into(),
                risk: 90.into(),
            }),
        ])
        .walks(5, 6)
        .prove(Prove::<Account>::new().context::<CurrentActor>())
        .run()
        .expect_err("a negative deposit overdraws");
    assert_eq!(
        rule_standing(&not.report, &RuleId::new("Account", "NeverOverdrawn")),
        Standing::Broken
    );
    assert_eq!(
        rule_standing(
            &not.report,
            &RuleId::new("Account", "AFlaggedAccountStaysFlagged")
        ),
        Standing::Proved
    );
    // The search sent the deposit the proof found, and shows it as a story.
    let overdrawn = rule(&not.report, &RuleId::new("Account", "NeverOverdrawn"));
    assert!(
        (overdrawn.story.iter().flatten())
            .filter_map(ScriptStep::command)
            .any(|command| command.starts_with("DepositMoney") && command.contains("amount: -")),
        "{not}"
    );
    // A death is shown, and does not fail the verification by itself.
    assert!(
        not.message
            .contains("! Account.DepositMoney dies: Int addition overflowed"),
        "{not}"
    );
}
