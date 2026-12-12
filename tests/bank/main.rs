//! The example bank: upstream's Bank stories (cluster-domain and cloudflare-domain) and the rules
//! it keeps; views, projections and queries on it, and who reads them; and blocks keyed by an org
//! (Key.test.ts).

mod accounts;
mod customers;
mod fraud;
mod keys;
mod projection_failures;
mod projections;
mod queries;
mod reads;
mod transfers;
mod views;

use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank().unwrap()).stub::<Score>().stub::<Refund>()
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

/// The account a customer opened in their own name: their id is their name.
fn opened_by(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        customer_id: owner.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

/// Upstream: cloudflare-domain Bank.verify.test.ts "the bank keeps its promises": one run, each
/// command sent by a customer and by a support agent, as each one's request context allows.
#[test]
#[story]
fn the_bank_keeps_its_rules() {
    let report = Verify::new(&in_memory())
        .provide(CurrentActor::Customer("c-1"))
        .provide(CurrentActor::Agent("support-7"))
        .commands([
            act(RegisterCustomer {
                customer_id: "c-1",
                name: "sam",
                username: "sam",
                tax_id: "tax-sam",
            }),
            act(RegisterCustomer {
                customer_id: "c-2",
                name: "alex",
                username: "sam",
                tax_id: "tax-alex",
            }),
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
            act(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") }),
            act(DepositMoney { account_id: "a-1", amount: 700 }),
            act(DepositMoney { account_id: "a-1", amount: 20_000 }),
            act(DepositMoney { account_id: "c-1-main", amount: 700 }),
            act(WithdrawMoney { account_id: "a-1", amount: 400 }),
            act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 300 }),
            act(RequestTransfer { transfer_id: "t-2", from: "a-1", to: "a-2", amount: 10_000 }),
            act(ChangeOwner { account_id: "c-1-main", customer_id: "c-2" }),
            act(FreezeAccount { account_id: "c-1-main", reason: "kyc" }),
        ])
        .walks(50, 10)
        .run()
        .expect("no sequence breaks a rule");
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Account.NeverOverdrawn (invariant): checked, looked at 378 times",
            "  ✓ Account.WithinDailyLimit (invariant): checked, looked at 378 times",
            "  ✓ Account.AClosedAccountStaysClosed (transition): checked, looked at 375 times",
            "  ✓ Account.AFrozenAccountStaysFrozen (transition): checked, looked at 375 times",
            "  ✓ Account.MoneyLeavesOnlyByWithdrawalOrTransfer (transition): checked, looked at 375 times",
            "  ✓ Account.OnlyAnAgentChangesTheOwner (transition): checked, looked at 375 times",
            "  ✓ UsernameClaim.AClaimedNameStaysWithItsHolder (transition): checked, looked at 190 times",
            "  ✓ ContactDetails.AnAddressIsSealedForItsCustomer (transition): checked, looked at 136 times",
            "  ✓ RegisterCustomer.TheNameGoesToWhoRegistered (transition): checked, looked at 190 times",
            "      not proved: a decision's rules are only checked (the decision prover is not ported)",
            "  ✓ RegisterCustomer.OnlyAFreeNameIsClaimed (transition): checked, looked at 190 times",
            "      not proved: a decision's rules are only checked (the decision prover is not ported)",
            "  ✓ Bank.TransfersLoseNoMoney (model invariant): checked, looked at 2008 times",
            "  ✓ Bank.NoTransferLeftPending (model invariant): checked, looked at 2008 times",
            "  ✓ Bank.AClaimedNameBelongsToItsCustomer (relation): checked, looked at 2008 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Bank.ARegisteredCustomerHoldsTheirName (relation): checked, looked at 2008 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Bank.EveryTransferEnds (eventually): checked, looked at 752 times",
            "  ✓ Bank.AnAccountHoldsMoney (sometimes): reached, looked at 55 times",
            "  752 sequences run",
        ]
        .join("\n")
    );
}
