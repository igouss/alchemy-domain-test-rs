use crate::account::{
    Account, AccountActivity, AccountCard, AccountCards, AccountEvent, AccountHolder, AccountState,
    AccountSummary, BalanceCard, BalanceCards, BringForward, ClearFreezes, DeleteAccount,
    ForgetOwner, RestateBalances, Statement,
};
use crate::customer::{
    AddressBook, ClaimState, ContactDetails, Customer, CustomerAddress, CustomerDashboard,
    CustomerState, DeleteCustomer, EraseCustomer, MainAccountProvisioning, Registration,
    ReleaseUsername, UsernameClaim,
};
use crate::fraud::{DailyOutflow, FraudReview};
use crate::ledger::{AccountMovements, AccountTotal, Ledger, LedgerMovements, LedgerTotals};
use crate::risk::{LargeMovements, MovementTiers, RepeatedMovements};
use crate::settlement::SettlementRefund;
use crate::statement::{StatementDelivery, StatementMailing};
use crate::transfer::{
    AccountTransfers, ExecuteTransfer, Transfer, TransferApprovalDeadline, TransferExecution,
    TransferParties, TransferState, TransferStatus,
};
use alchemy_domain_test::model::{DefinitionError, ModelBuilder};
use alchemy_domain_test::prelude::*;

/// The bank. Each run writes its ledger to a `LedgerStore` of its own,
/// which its queries read and a story's `resource` step checks.
///
/// # Errors
/// When its declaration has a problem: a [`DefinitionError`]. It has
/// none: every story of the bank builds it.
pub fn bank() -> Result<Model, DefinitionError> {
    let blocks = Model::builder("Bank")
        .aggregate(Account)
        .aggregate(Transfer)
        .aggregate(StatementMailing)
        .aggregate(Customer)
        .aggregate(UsernameClaim)
        .aggregate(ContactDetails)
        .decision(Registration)
        .view(AccountSummary.validated_by(|_| AccountSummary))
        .view(AccountActivity.validated_by(|_| AccountActivity))
        .view(DailyOutflow)
        .view(TransferStatus.validated_by(|_| TransferStatus))
        .view(Statement.validated_by(|_| Statement))
        .view(AccountTransfers.validated_by(|_| AccountTransfers))
        .view(LargeMovements)
        .view(RepeatedMovements)
        .view(MovementTiers)
        .view(TransferParties)
        .view(AccountHolder)
        .view(CustomerDashboard.validated_by(|_| CustomerDashboard))
        .projection(|resources| Ledger { store: resources.shared() })
        .projection(|_| BalanceCards)
        .projection(|_| AccountCards)
        .stream(BalanceCard)
        .stream(AccountCard.validated_by(|_| AccountCard))
        .rewrite::<ForgetOwner>()
        .rewrite::<ClearFreezes>()
        .rewrite::<RestateBalances>()
        .rewrite::<DeleteAccount>()
        .rewrite::<ReleaseUsername>()
        .rewrite::<DeleteCustomer>()
        .compaction(BringForward, |_| BringForward)
        .paged_query(AccountMovements, |resources| LedgerMovements { store: resources.shared() })
        .query(AccountTotal, |resources| LedgerTotals { store: resources.shared() })
        .query(CustomerAddress, |_| AddressBook)
        .policy(|_| MainAccountProvisioning)
        .policy(|_| FraudReview)
        .policy(|_| SettlementRefund)
        .policy(|_| TransferExecution)
        .policy(|_| TransferApprovalDeadline)
        .policy(|_| StatementDelivery)
        .saga(ExecuteTransfer, |_| ExecuteTransfer)
        .saga(EraseCustomer, |_| EraseCustomer);
    kept_by(blocks).build()
}

/// The rules the bank keeps across its aggregates, added to its blocks.
fn kept_by(blocks: ModelBuilder) -> ModelBuilder {
    blocks
        // Every cent a transfer takes out of an account is paid into another,
        // paid back, or recorded as stranded.
        .invariant(
            "TransfersLoseNoMoney",
            rule!(|bank| {
                let (mut taken, mut given) = (Int::default(), Int::default());
                for (_, event) in bank.events(Account) {
                    match event {
                        AccountEvent::TransferDebited { amount, .. } => taken += *amount,
                        AccountEvent::TransferCredited { amount, .. }
                        | AccountEvent::TransferRefunded { amount, .. }
                        | AccountEvent::RefundStranded { amount, .. } => given += *amount,
                        _ => {}
                    }
                }
                taken == given
            }),
        )
        .invariant(
            "NoTransferLeftPending",
            rule!(|bank| {
                bank.instances(Transfer)
                    .all(|(_, state)| !matches!(state, TransferState::Pending(_)))
            }),
        )
        .eventually(
            "EveryTransferEnds",
            rule!(|bank| {
                (bank.instances(Transfer)).all(|(_, state)| {
                    matches!(state, TransferState::Completed | TransferState::Failed { .. })
                })
            }),
        )
        .relation(
            "AClaimedNameBelongsToItsCustomer",
            (Customer, UsernameClaim),
            rule!(|(customer, claim)| match claim.state {
                ClaimState::Claimed { customer_id } if customer_id == customer.id() => {
                    matches!(customer.state, CustomerState::Registered { username, .. }
                        if username == claim.id())
                }
                _ => true,
            }),
        )
        .relation(
            "ARegisteredCustomerHoldsTheirName",
            (Customer, UsernameClaim),
            rule!(|(customer, claim)| match customer.state {
                CustomerState::Registered { username, .. } if username == claim.id() => {
                    matches!(claim.state, ClaimState::Claimed { customer_id }
                        if customer_id == customer.id())
                }
                _ => true,
            }),
        )
        // The bank can be used: a customer can end up with money in an account.
        .sometimes(
            "AnAccountHoldsMoney",
            rule!(|bank| {
                bank.instances(Account)
                    .any(|(_, state)| matches!(state, AccountState::Open(open) if open.balance > 0))
            }),
        )
}
