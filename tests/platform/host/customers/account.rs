//! Accounts: opened for a customer, with deposits and notes, never overdrawn.

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct AccountState {
    pub customer_id: String,
    pub owner: String,
    pub balance: i64,
    pub notes: u32,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    Opened { customer_id: String, owner: String },
    Deposited { amount: i64, balance: i64 },
    Noted { text: String },
    BroughtForward { state: AccountState },
}

pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = (Open, Deposit, Note);
    fn evolve(mut account: AccountState, event: &AccountEvent, _: &Envelope<'_>) -> AccountState {
        match event {
            AccountEvent::Opened { customer_id, owner } => {
                account.customer_id.clone_from(customer_id);
                account.owner.clone_from(owner);
            }
            AccountEvent::Deposited { balance, .. } => account.balance = *balance,
            AccountEvent::Noted { .. } => account.notes += 1,
            AccountEvent::BroughtForward { state } => account = state.clone(),
        }
        account
    }
    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![Invariant::new("neverOverdrawn", |account| account.balance >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Open {
    pub id: String,
    pub customer_id: String,
    pub owner: String,
}

impl Command for Open {
    const NAME: &'static str = "Open";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Open> for Account {
    fn target(command: &Open) -> String {
        command.id.clone()
    }
    fn decide(_: &AccountState, command: &Open, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Never> {
        Ok(vec![AccountEvent::Opened {
            customer_id: command.customer_id.clone(),
            owner: command.owner.clone(),
        }])
    }
    fn reply(_: &AccountState, _: &Open) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Deposit {
    pub id: String,
    pub amount: i64,
}

impl Command for Deposit {
    const NAME: &'static str = "Deposit";
    type Rejection = Never;
    /// The balance after it.
    type Reply = i64;
    type Context = ();
}

impl Handles<Deposit> for Account {
    fn target(command: &Deposit) -> String {
        command.id.clone()
    }
    fn decide(
        account: &AccountState,
        command: &Deposit,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, Never> {
        Ok(vec![AccountEvent::Deposited {
            amount: command.amount,
            balance: account.balance + command.amount,
        }])
    }
    fn reply(account: &AccountState, _: &Deposit) -> i64 {
        account.balance
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Note {
    pub id: String,
    pub text: String,
}

impl Command for Note {
    const NAME: &'static str = "Note";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Note> for Account {
    fn target(command: &Note) -> String {
        command.id.clone()
    }
    fn decide(_: &AccountState, command: &Note, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Never> {
        Ok(vec![AccountEvent::Noted { text: command.text.clone() }])
    }
    fn reply(_: &AccountState, _: &Note) {}
}
