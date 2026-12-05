use super::account::{Account, AccountSummary, FraudScreening};
use super::transfer::{ExecuteTransfer, Transfer, TransferExecution, TransferState};
use alchemy_domain_test::*;

pub fn bank() -> Model {
    Model::new("Bank")
        .aggregate::<Account>()
        .aggregate::<Transfer>()
        .view::<AccountSummary, Account>()
        .policy(FraudScreening)
        .policy(TransferExecution)
        .saga(ExecuteTransfer)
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
