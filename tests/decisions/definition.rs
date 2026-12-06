//! What a model needs to decide a decision's command: the decision, and one
//! decider per command.

use super::{Account, AccountEvent, Balance, Customer, Deposit, Registration, Transfer, transfer};
use alchemy_domain_test::model::{BlockKind, Decider, DefinitionProblem, NotInModel, OnAggregate};
use alchemy_domain_test::prelude::*;

/// A decision of a command its aggregate already decides.
pub struct DepositTwice;

impl Decision for DepositTwice {
    const NAME: &'static str = "DepositTwice";
    type Command = Deposit;
    type Reads = Slot<Account>;
    fn reads(cmd: &Deposit) -> String {
        cmd.account.clone()
    }
    fn decide(account: &mut Self::Reads, cmd: &Deposit, _: &Cx<'_>) -> Result<(), Never> {
        account.record(AccountEvent::Deposited { amount: cmd.amount });
        account.record(AccountEvent::Deposited { amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Deposit) {}
}

#[test]
fn a_model_without_the_decision_cannot_decide_its_command() {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .build()
        .unwrap();
    let failure = Story::new(model)
        .scenario()
        .when(transfer(1))
        .outcome()
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "When: nothing in the model Accounts decides TransferMoney: list it in its aggregate's commands, or host the decision of it"
    );
    let Err(unhosted) = Model::builder("Registrations")
        .aggregate::<Customer>()
        .decision::<Registration>()
        .build()
    else {
        panic!("a model with a decision over an aggregate it lacks is built");
    };
    assert_eq!(
        unhosted.problems,
        [DefinitionProblem::Unhosted {
            by: OnAggregate::Decision("RegisterCustomer".into()),
            why: NotInModel::Absent {
                model: "Registrations".into(),
                kind: BlockKind::Aggregate,
                name: "UsernameClaim".into(),
            },
        }]
    );
    let Err(twice) = Model::builder("Twice")
        .aggregate::<Account>()
        .decision::<Transfer>()
        .decision::<Transfer>()
        .build()
    else {
        panic!("a model with a decision twice is built");
    };
    assert_eq!(
        twice.problems,
        [DefinitionProblem::Duplicate {
            kind: BlockKind::Decision,
            name: "TransferMoney".into(),
        }]
    );
}

#[test]
fn a_command_has_one_decider() {
    let Err(twice) = Model::builder("Twice")
        .aggregate::<Account>()
        .decision::<DepositTwice>()
        .build()
    else {
        panic!("a model with two deciders of a command is built");
    };
    assert_eq!(
        twice.problems,
        [DefinitionProblem::TwoDeciders {
            command: "Deposit".into(),
            first: Decider::Aggregate("Account".into()),
            second: Decider::Decision("DepositTwice".into()),
        }]
    );
}

/// Lists `Deposit` twice, the second time in a nested list.
pub struct Twins;

impl Aggregate for Twins {
    const NAME: &'static str = "Twins";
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
    fn decide(_: &Balance, _: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Never> {
        Ok(Vec::new())
    }
    fn reply(_: &Balance, _: &Deposit) {}
}

#[test]
fn a_command_listed_twice_has_two_deciders() {
    // A nested list is read through: the second `Deposit` is found in it.
    let Err(twice) = Model::builder("Twice").aggregate::<Twins>().build() else {
        panic!("a model whose aggregate lists a command twice is built");
    };
    assert_eq!(
        twice.problems,
        [DefinitionProblem::TwoDeciders {
            command: "Deposit".into(),
            first: Decider::Aggregate("Twins".into()),
            second: Decider::Aggregate("Twins".into()),
        }]
    );
}
