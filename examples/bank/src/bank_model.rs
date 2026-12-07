use crate::account::{
    Account, AccountActivity, AccountCard, AccountCards, AccountHolder, AccountSummary,
    BringForward, ClearFreezes, DeleteAccount, ForgetOwner, HolderCard, HolderCards,
    RestateBalances, Statement,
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
use alchemy_domain_test::prelude::*;

/// The bank. Each run writes its ledger to a `LedgerStore` of its own,
/// which its queries read and a story's `resource` step checks.
///
/// # Panics
/// When its declaration has a problem (`build`'s `DefinitionError`). It
/// has none: every story of the bank builds it.
#[must_use]
pub fn bank() -> Model {
    Model::builder("Bank")
        .aggregate(Account)
        .aggregate(Transfer)
        .aggregate(StatementMailing)
        .view(AccountSummary)
        .view(AccountActivity)
        .view(DailyOutflow)
        .view(TransferStatus)
        .view(Statement)
        .view(AccountTransfers)
        .view(LargeMovements)
        .view(RepeatedMovements)
        .view(MovementTiers)
        .view(TransferParties)
        .view(AccountHolder)
        .projection(|resources| Ledger { store: resources.shared() })
        .projection(|_| AccountCards)
        .projection(|_| HolderCards)
        .stream(AccountCard)
        .stream(HolderCard)
        .rewrite::<ForgetOwner>()
        .rewrite::<ClearFreezes>()
        .rewrite::<RestateBalances>()
        .rewrite::<DeleteAccount>()
        .compaction(BringForward, |_| BringForward)
        .paged_query(AccountMovements, |resources| LedgerMovements { store: resources.shared() })
        .query(AccountTotal, |resources| LedgerTotals { store: resources.shared() })
        .policy(|_| FraudReview)
        .policy(|_| SettlementRefund)
        .policy(|_| TransferExecution)
        .policy(|_| TransferApprovalDeadline)
        .policy(|_| StatementDelivery)
        .saga(ExecuteTransfer, |_| ExecuteTransfer)
        .invariant("NoTransferLeftPending", |bank| {
            bank.instances(Transfer).all(|(_, state)| !matches!(state, TransferState::Pending(_)))
        })
        .eventually("EveryTransferEnds", |bank| {
            (bank.instances(Transfer)).all(|(_, state)| {
                matches!(state, TransferState::Completed | TransferState::Failed { .. })
            })
        })
        .sometimes("ATransferCompletes", |bank| {
            bank.instances(Transfer).any(|(_, state)| *state == TransferState::Completed)
        })
        .build()
        .expect("the bank is well defined")
}
