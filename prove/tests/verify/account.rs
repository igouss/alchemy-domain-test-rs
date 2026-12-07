//! The bank example's account (`examples/bank`): the search sends the deposit
//! its proof found, and breaks `NeverOverdrawn` with it.

use super::{rule, rule_standing};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{RuleId, Standing};
use bank_domain::{Account, CurrentActor, DepositMoney, FreezeAccount, OpenAccount, WithdrawMoney};

#[test]
#[story]
fn the_account_is_broken_by_the_command_its_proof_found() {
    let model = InMemory::new(Model::builder("Bank").aggregate(Account).build().unwrap());
    let not = Verify::new(&model)
        .provide(CurrentActor::Customer("ann"))
        .commands([
            act(OpenAccount { account_id: "a-1", owner: "ann", tax_id: "t" }),
            // The proof's deposit is to the account its solver named, the
            // empty id: an account the search must open to send it there.
            act(OpenAccount { account_id: "", owner: "ann", tax_id: "t" }),
            act(DepositMoney { account_id: "a-1", amount: 50 }),
            act(WithdrawMoney { account_id: "a-1", amount: 30 }),
            act(FreezeAccount { account_id: "a-1", reason: "kyc" }),
        ])
        .walks(5, 6)
        .prove(Prove::new(Account).context::<CurrentActor>())
        .run()
        .expect_err("a negative deposit overdraws");
    assert_eq!(
        rule_standing(&not.report, &RuleId::new("Account", "NeverOverdrawn")),
        Standing::Broken
    );
    for transition in ["AClosedAccountStaysClosed", "AFrozenAccountStaysFrozen"] {
        assert_eq!(
            rule_standing(&not.report, &RuleId::new("Account", transition)),
            Standing::Proved,
            "{transition}"
        );
    }
    // The search sent the deposit the proof found, and shows it as a story.
    let overdrawn = rule(&not.report, &RuleId::new("Account", "NeverOverdrawn"));
    assert!(
        (overdrawn.story.iter().flatten())
            .filter_map(ScriptStep::command)
            .any(|command| command.starts_with("DepositMoney") && command.contains("amount: -")),
        "{not}"
    );
    // A death is shown, and does not fail the verification by itself.
    assert!(not.message.contains("! Account.DepositMoney dies: Int addition overflowed"), "{not}");
}
