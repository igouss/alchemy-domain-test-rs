use crate::account::{
    Account, AccountCard, AccountCards, AccountHolder, AccountSummary, BringForward, ClearFlags,
    DeleteAccount, ForgetOwner, FraudScreening, HolderCard, HolderCards, RestateBalances,
};
use crate::ledger::{AccountMovements, AccountTotal, Ledger};
use crate::risk::{LargeMovements, MovementReview, MovementTiers, RepeatedMovements};
use crate::statement::{Statement, StatementDelivery};
use crate::transfer::{
    ExecuteTransfer, Transfer, TransferExecution, TransferParties, TransferState,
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
        .aggregate::<Account>()
        .aggregate::<Transfer>()
        .aggregate::<Statement>()
        .view::<AccountSummary>()
        .view::<LargeMovements>()
        .view::<RepeatedMovements>()
        .view::<MovementTiers>()
        .view::<TransferParties>()
        .view::<AccountHolder>()
        .projection_with(|resources| Ledger {
            store: resources.shared(),
        })
        .projection::<AccountCards>()
        .projection::<HolderCards>()
        .stream::<AccountCard>()
        .stream::<HolderCard>()
        .rewrite::<ForgetOwner>()
        .rewrite::<ClearFlags>()
        .rewrite::<RestateBalances>()
        .rewrite::<DeleteAccount>()
        .compaction::<BringForward>()
        .paged_query_with(|resources| AccountMovements {
            store: resources.shared(),
        })
        .query_with(|resources| AccountTotal {
            store: resources.shared(),
        })
        .policy::<FraudScreening>()
        .policy::<MovementReview>()
        .policy::<TransferExecution>()
        .policy::<StatementDelivery>()
        .saga::<ExecuteTransfer>()
        .eventually("EveryTransferEnds", |bank| {
            bank.instances::<Transfer>()
                .all(|(_, state)| *state != TransferState::Pending)
        })
        .sometimes("ATransferCompletes", |bank| {
            bank.instances::<Transfer>()
                .any(|(_, state)| *state == TransferState::Completed)
        })
        .build()
        .expect("the bank is well defined")
}
