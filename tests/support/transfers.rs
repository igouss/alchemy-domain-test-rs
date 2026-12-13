//! Accounts that a decision transfers money between, as upstream's DecisionApi.test.ts has them.

use alchemy_domain_test::decision::{Decision, DecisionReplies, DecisionTransition, Slot};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Invariant, Message, rule, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum AccountEvent {
    Deposited { amount: i64 },
    TransferSent { to: String, amount: i64 },
    TransferReceived { from: String, amount: i64 },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Balance {
    pub balance: i64,
}

#[derive(Debug, Block)]
pub(crate) struct Account;

impl Aggregate for Account {
    type State = Balance;
    type Event = AccountEvent;
    type Commands = Deposit;
    fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
        let balance = match event {
            AccountEvent::Deposited { amount } | AccountEvent::TransferReceived { amount, .. } => {
                account.balance + amount
            }
            AccountEvent::TransferSent { amount, .. } => account.balance - amount,
        };
        Balance { balance }
    }
    fn invariants() -> Vec<Invariant<Balance>> {
        vec![Invariant::new("NeverOverdrawn", rule!(|account| account.balance >= 0))]
    }
}

/// A command one aggregate decides, next to the ones decisions decide.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Deposit {
    pub account: String,
    pub amount: i64,
}

impl Handles<Deposit> for Account {
    fn target(command: &Deposit) -> String {
        command.account.clone()
    }
    fn decide(_: &Balance, cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
        Ok(vec![AccountEvent::Deposited { amount: cmd.amount }])
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct InsufficientFunds {
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = InsufficientFunds, reply = Balance)]
pub(crate) struct TransferMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

/// Takes from one account what it gives the other.
#[derive(Debug)]
pub(crate) struct Transfer;

impl Decision for Transfer {
    type Command = TransferMoney;
    type Reads = (Slot<Account>, Slot<Account>);
    fn reads(cmd: &TransferMoney) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &TransferMoney,
        _: &Cx<'_>,
    ) -> Result<(), InsufficientFunds> {
        let balance = from.state().balance;
        if cmd.amount > balance {
            return Err(InsufficientFunds { balance });
        }
        from.record(AccountEvent::TransferSent { to: cmd.to.clone(), amount: cmd.amount });
        to.record(AccountEvent::TransferReceived { from: cmd.from.clone(), amount: cmd.amount });
        Ok(())
    }
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "MoneyIsConserved",
            rule!(|step| {
                let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
                total(step.after()) == total(step.before())
            }),
        )]
    }
}

impl DecisionReplies for Transfer {
    fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
        from.state().clone()
    }
}

#[story]
pub(crate) fn transfer(amount: i64) -> TransferMoney {
    TransferMoney { from: "a", to: "b", amount }
}
