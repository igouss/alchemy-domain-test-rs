//! The example bank: upstream's Bank stories (cluster-domain and cloudflare-domain) and the rules
//! it keeps; views, projections and queries on it; and blocks keyed by an org (Key.test.ts).

mod accounts;
mod customers;
mod fraud;
mod keys;
mod projections;
mod queries;
mod transfers;
mod views;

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

/// The account a customer opened in their own name: their id is their name.
fn opened_by(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        customer_id: owner.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

/// Upstream: cloudflare-domain Bank.verify.test.ts "the bank keeps its promises", as a customer
#[test]
#[story]
fn the_bank_keeps_its_rules() {
    let report = Verify::new(&in_memory())
        .provide(CurrentActor::Customer("c-1"))
        .commands([
            act(RegisterCustomer {
                customer_id: "c-1",
                name: "sam",
                username: "sam",
                tax_id: "tax-sam",
            }),
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
            act(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") }),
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
            "  ✓ Account.NeverOverdrawn (invariant): checked, looked at 860 times",
            "  ✓ Account.WithinDailyLimit (invariant): checked, looked at 860 times",
            "  ✓ Account.AClosedAccountStaysClosed (transition): checked, looked at 860 times",
            "  ✓ Account.AFrozenAccountStaysFrozen (transition): checked, looked at 860 times",
            "  ✓ Account.MoneyLeavesOnlyByWithdrawalOrTransfer (transition): checked, looked at 860 times",
            "  ✓ Account.OnlyAnAgentChangesTheOwner (transition): checked, looked at 860 times",
            "  ✓ UsernameClaim.AClaimedNameStaysWithItsHolder (transition): checked, looked at 270 times",
            "  ✓ ContactDetails.AnAddressIsSealedForItsCustomer (transition): checked, looked at 321 times",
            "  ✓ RegisterCustomer.TheNameGoesToWhoRegistered (transition): checked, looked at 270 times",
            "      not proved: a decision's rules are only checked (the decision prover is not ported)",
            "  ✓ RegisterCustomer.OnlyAFreeNameIsClaimed (transition): checked, looked at 270 times",
            "      not proved: a decision's rules are only checked (the decision prover is not ported)",
            "  ✓ Bank.TransfersLoseNoMoney (model invariant): checked, looked at 3127 times",
            "  ✓ Bank.NoTransferLeftPending (model invariant): checked, looked at 3127 times",
            "  ✓ Bank.AClaimedNameBelongsToItsCustomer (relation): checked, looked at 3127 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Bank.ARegisteredCustomerHoldsTheirName (relation): checked, looked at 3127 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Bank.EveryTransferEnds (eventually): checked, looked at 869 times",
            "  ✓ Bank.AnAccountHoldsMoney (sometimes): reached, looked at 130 times",
            "  869 sequences run",
        ]
        .join("\n")
    );
}

/// Upstream: cloudflare-domain Bank.verify.test.ts "the bank keeps its promises", as a support
/// agent: what only an agent does, and registrations no customer session can send for another.
#[test]
#[story]
fn the_bank_keeps_its_rules_when_an_agent_acts() {
    let report = Verify::new(&in_memory())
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
            act(DepositMoney { account_id: "c-1-main", amount: 700 }),
            act(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") }),
            act(ChangeOwner { account_id: "c-1-main", customer_id: "c-2" }),
            act(FreezeAccount { account_id: "c-1-main", reason: "kyc" }),
        ])
        .depth(3)
        .walks(20, 8)
        .run()
        .expect("no sequence breaks a rule");
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Account.NeverOverdrawn (invariant): checked, looked at 261 times",
            "  ✓ Account.WithinDailyLimit (invariant): checked, looked at 261 times",
            "  ✓ Account.AClosedAccountStaysClosed (transition): checked, looked at 257 times",
            "  ✓ Account.AFrozenAccountStaysFrozen (transition): checked, looked at 257 times",
            "  ✓ Account.MoneyLeavesOnlyByWithdrawalOrTransfer (transition): checked, looked at 257 times",
            "  ✓ Account.OnlyAnAgentChangesTheOwner (transition): checked, looked at 257 times",
            "  ✓ UsernameClaim.AClaimedNameStaysWithItsHolder (transition): checked, looked at 193 times",
            "  ✓ ContactDetails.AnAddressIsSealedForItsCustomer (transition): checked, looked at 146 times",
            "  ✓ RegisterCustomer.TheNameGoesToWhoRegistered (transition): checked, looked at 193 times",
            "      not proved: a decision's rules are only checked (the decision prover is not ported)",
            "  ✓ RegisterCustomer.OnlyAFreeNameIsClaimed (transition): checked, looked at 193 times",
            "      not proved: a decision's rules are only checked (the decision prover is not ported)",
            "  ✓ Bank.TransfersLoseNoMoney (model invariant): checked, looked at 886 times",
            "  ✓ Bank.NoTransferLeftPending (model invariant): checked, looked at 886 times",
            "  ✓ Bank.AClaimedNameBelongsToItsCustomer (relation): checked, looked at 886 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Bank.ARegisteredCustomerHoldsTheirName (relation): checked, looked at 886 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Bank.EveryTransferEnds (eventually): checked, looked at 278 times",
            "  ✓ Bank.AnAccountHoldsMoney (sometimes): reached, looked at 51 times",
            "  278 sequences run",
        ]
        .join("\n")
    );
}
