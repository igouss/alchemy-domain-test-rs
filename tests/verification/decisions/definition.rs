//! What a model needs to decide a decision's command: the decision, and one
//! decider per command.

use super::{Customer, Registration};
use crate::transfers::{
    Account, AccountEvent, Balance, Deposit, InsufficientFunds, Transfer, TransferMoney, transfer,
};
use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::model::{
    BlockKind, BlockRef, DefinitionProblem, ModelBuilder, NotInModel, OnAggregate,
};
use alchemy_domain_test::{Aggregate, Block, Cx, Envelope, Handles, InMemory, Model, Story, story};
use std::convert::Infallible;

/// A decision of a command its aggregate already decides.
pub(super) struct DepositTwice;

impl Decision for DepositTwice {
    type Command = Deposit;
    type Reads = Slot<Account>;
    fn reads(cmd: &Deposit) -> String {
        cmd.account.clone()
    }
    fn decide(account: &mut Self::Reads, cmd: &Deposit, _: &Cx<'_>) -> Result<(), Infallible> {
        account.record(AccountEvent::Deposited { amount: cmd.amount });
        account.record(AccountEvent::Deposited { amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Deposit) {}
}

/// Another decision of the command `Transfer` decides.
pub(super) struct TransferAgain;

impl Decision for TransferAgain {
    type Command = TransferMoney;
    type Reads = Slot<Account>;
    fn reads(cmd: &TransferMoney) -> String {
        cmd.from.clone()
    }
    fn decide(_: &mut Self::Reads, _: &TransferMoney, _: &Cx<'_>) -> Result<(), InsufficientFunds> {
        Ok(())
    }
    fn reply(from: &Self::Reads, _: &TransferMoney) -> Balance {
        from.state().clone()
    }
}

#[test]
#[story]
fn a_model_without_the_decision_cannot_decide_its_command() {
    let model = Model::builder("Accounts").aggregate(Account).build().unwrap();
    let failure = Story::new().when(transfer(1)).outcome_on(&InMemory::new(model)).unwrap_err();
    assert_eq!(
        failure.reason(),
        "When: nothing in the model Accounts decides TransferMoney: list it in its aggregate's commands, or host the decision of it"
    );
    let Err(unhosted) =
        Model::builder("Registrations").aggregate(Customer).decision(Registration).build()
    else {
        panic!("a model with a decision over an aggregate it lacks is built");
    };
    assert_eq!(
        unhosted.problems,
        [DefinitionProblem::Unhosted {
            by: BlockRef { kind: OnAggregate::Decision, name: "RegisterCustomer" },
            why: NotInModel::Absent {
                model: "Registrations",
                block: BlockRef { kind: BlockKind::Aggregate, name: "UsernameClaim" },
            },
        }]
    );
}

/// Upstream: Decision.test.ts "two decisions for one command is a definition error"
#[test]
#[story]
fn a_command_has_one_decider() {
    let implemented_twice = |model: ModelBuilder| {
        let Err(twice) = model.build() else {
            panic!("a model with two deciders of a command is built");
        };
        twice.problems.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    let by_its_aggregate = Model::builder("Twice").aggregate(Account).decision(DepositTwice);
    let declared_after = Model::builder("Twice").decision(DepositTwice).aggregate(Account);
    for model in [by_its_aggregate, declared_after] {
        assert_eq!(
            implemented_twice(model),
            ["Deposit is implemented by Account and by the decision Deposit"]
        );
    }
    let listed_twice =
        Model::builder("Twice").aggregate(Account).decision(Transfer).decision(Transfer);
    let by_two_decisions =
        Model::builder("Twice").aggregate(Account).decision(Transfer).decision(TransferAgain);
    for model in [listed_twice, by_two_decisions] {
        assert_eq!(
            implemented_twice(model),
            ["TransferMoney is implemented by the decision TransferMoney and by another decision"]
        );
    }
}

/// Lists `Deposit` twice, the second time in a nested list.
#[derive(Block)]
pub(super) struct Twins;

impl Aggregate for Twins {
    type State = Balance;
    type Event = AccountEvent;
    type Commands = (Deposit, ((), Deposit));
    fn evolve(account: Balance, _: &AccountEvent, _: &Envelope<'_>) -> Balance {
        account
    }
}

impl Handles<Deposit> for Twins {
    fn target(command: &Deposit) -> String {
        command.account.clone()
    }
    fn decide(_: &Balance, _: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
        Ok(Vec::new())
    }
    fn reply(_: &Balance, _: &Deposit) {}
}

#[test]
#[story]
fn an_aggregate_lists_a_command_once() {
    // A nested list is read through: the second `Deposit` is found in it.
    let Err(twice) = Model::builder("Twice").aggregate(Twins).build() else {
        panic!("a model whose aggregate lists a command twice is built");
    };
    assert_eq!(
        twice.problems,
        [DefinitionProblem::ListedTwice { aggregate: "Twins", command: "Deposit" }]
    );
}
