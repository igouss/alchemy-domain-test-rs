//! The example bank's stories: upstream's two Bank.story.test.ts files
//! (cluster-domain and cloudflare-domain), each marked with its source, and
//! the rules the bank keeps.

mod accounts;
mod fraud;
mod transfers;

use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank()).stub::<Score>().stub::<Refund>()
}

/// The account a customer opened, as upstream's stories open it: every
/// one in sam's name.
fn opened(customer_id: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        customer_id: customer_id.into(),
        owner: "sam".into(),
        tax_id: Redacted::new("tax-sam".into()),
    }
}

#[test]
#[story]
fn the_bank_keeps_its_rules() {
    let report = Verify::new(&in_memory())
        .provide(CurrentActor::Customer("c-1"))
        .commands([
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
            act(DepositMoney { account_id: "a-1", amount: 700 }),
            act(DepositMoney { account_id: "a-1", amount: 20_000 }),
            act(WithdrawMoney { account_id: "a-1", amount: 400 }),
            act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 300 }),
            act(RequestTransfer { transfer_id: "t-2", from: "a-1", to: "a-2", amount: 10_000 }),
        ])
        .depth(3)
        .walks(50, 10)
        .run()
        .expect("no sequence breaks a rule");
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Account.NeverOverdrawn (invariant): checked, looked at 424 times",
            "  ✓ Account.WithinDailyLimit (invariant): checked, looked at 424 times",
            "  ✓ Account.AClosedAccountStaysClosed (transition): checked, looked at 424 times",
            "  ✓ Account.AFrozenAccountStaysFrozen (transition): checked, looked at 424 times",
            "  ✓ Bank.NoTransferLeftPending (model invariant): checked, looked at 1817 times",
            "  ✓ Bank.EveryTransferEnds (eventually): checked, looked at 449 times",
            "  ✓ Bank.ATransferCompletes (sometimes): reached, looked at 6 times",
            "  449 sequences run",
        ]
        .join("\n")
    );
}
