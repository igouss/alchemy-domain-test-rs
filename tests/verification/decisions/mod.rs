//! Decisions, commands decided against several instances at once (upstream's DecisionApi.test.ts):
//! the `DecisionBank` model the topics share is here.

mod deciding;
mod definition;
mod instances;
mod scheduling;
mod verifying;

use alchemy_domain_test::decision::{Decision, DecisionTransition, Slot};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Fold, Folds, Handles, InMemory, Invariant, Message,
    Model, RequestContext, View, rule, story,
};
use std::convert::Infallible;

// ------------------------------------------------------------ accounts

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
    fn reply(_: &Balance, _: &Deposit) {}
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
    fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
        from.state().clone()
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

// ------------------------------------------------------------ unique usernames

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) enum CustomerState {
    #[default]
    New,
    Registered {
        name: String,
        username: String,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum CustomerEvent {
    CustomerRegistered { name: String, username: String },
}

/// An aggregate that only folds: a decision records on it.
#[derive(Debug, Block)]
pub(crate) struct Customer;

impl Aggregate for Customer {
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = ();
    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        let CustomerEvent::CustomerRegistered { name, username } = event;
        CustomerState::Registered { name: name.clone(), username: username.clone() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) enum ClaimState {
    #[default]
    Free,
    Claimed {
        customer: String,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum ClaimEvent {
    UsernameClaimed { customer: String },
}

#[derive(Debug, Block)]
pub(crate) struct UsernameClaim;

impl Aggregate for UsernameClaim {
    type State = ClaimState;
    type Event = ClaimEvent;
    type Commands = ();
    fn evolve(_: ClaimState, event: &ClaimEvent, _: &Envelope<'_>) -> ClaimState {
        let ClaimEvent::UsernameClaimed { customer } = event;
        ClaimState::Claimed { customer: customer.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum RegistrationRejection {
    AlreadyRegistered,
    UsernameTaken,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = RegistrationRejection)]
pub(crate) struct RegisterCustomer {
    pub customer: String,
    pub name: String,
    pub username: String,
}

/// Registers a customer and claims their username, or neither.
#[derive(Debug)]
pub(crate) struct Registration;

impl Decision for Registration {
    type Command = RegisterCustomer;
    type Reads = (Slot<Customer>, Slot<UsernameClaim>);
    fn reads(cmd: &RegisterCustomer) -> (String, String) {
        (cmd.customer.clone(), cmd.username.clone())
    }
    fn decide(
        (customer, claim): &mut Self::Reads,
        cmd: &RegisterCustomer,
        _: &Cx<'_>,
    ) -> Result<(), RegistrationRejection> {
        if *customer.state() != CustomerState::New {
            return Err(RegistrationRejection::AlreadyRegistered);
        }
        if *claim.state() != ClaimState::Free {
            return Err(RegistrationRejection::UsernameTaken);
        }
        customer.record(CustomerEvent::CustomerRegistered {
            name: cmd.name.clone(),
            username: cmd.username.clone(),
        });
        claim.record(ClaimEvent::UsernameClaimed { customer: cmd.customer.clone() });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &RegisterCustomer) {}
}

// ------------------------------------------------------------ a decide that reads who sends

/// Who is sending: provided by the caller.
#[derive(Clone, Debug)]
pub(crate) struct CurrentActor {
    pub account: String,
}

impl RequestContext for CurrentActor {}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct NotOwner;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = CurrentActor, rejection = NotOwner)]
pub(crate) struct RefundMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Debug)]
pub(crate) struct Refund;

impl Decision for Refund {
    type Command = RefundMoney;
    type Reads = (Slot<Account>, Slot<Account>);
    fn reads(cmd: &RefundMoney) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &RefundMoney,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<(), NotOwner> {
        if cx.context().account != cmd.from {
            return Err(NotOwner);
        }
        from.record(AccountEvent::TransferSent { to: cmd.to.clone(), amount: cmd.amount });
        to.record(AccountEvent::TransferReceived { from: cmd.from.clone(), amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &RefundMoney) {}
}

// ------------------------------------------------------------ several instances under one name

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = InsufficientFunds, reply = PaidOut)]
pub(crate) struct PayOut {
    pub from: String,
    pub to: Vec<String>,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct PaidOut {
    pub balance: i64,
    pub paid: Vec<i64>,
}

/// Pays as many accounts as the command names.
#[derive(Debug)]
pub(crate) struct Payout;

impl Decision for Payout {
    type Command = PayOut;
    type Reads = (Slot<Account>, Vec<Slot<Account>>);
    fn reads(cmd: &PayOut) -> (String, Vec<String>) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &PayOut,
        _: &Cx<'_>,
    ) -> Result<(), InsufficientFunds> {
        let balance = from.state().balance;
        if cmd.amount * i64::try_from(cmd.to.len()).unwrap_or(i64::MAX) > balance {
            return Err(InsufficientFunds { balance });
        }
        for to in to {
            from.record(AccountEvent::TransferSent { to: to.id().to_string(), amount: cmd.amount });
            to.record(AccountEvent::TransferReceived {
                from: cmd.from.clone(),
                amount: cmd.amount,
            });
        }
        Ok(())
    }
    fn reply((from, to): &Self::Reads, _: &PayOut) -> PaidOut {
        PaidOut {
            balance: from.state().balance,
            paid: to.iter().map(|to| to.state().balance).collect(),
        }
    }
}

// ------------------------------------------------------------ what follows the events

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Transfers {
    pub balance: i64,
    pub transfers: u32,
}

/// Folds what decisions record, like any other event.
#[derive(Debug, View)]
#[view(name = "Balance", state = Transfers, sources(Account))]
pub(crate) struct BalanceView;

impl Folds<Account> for BalanceView {
    fn fold(s: Transfers, fold: &Fold<'_, Account>) -> Transfers {
        match fold.event {
            AccountEvent::Deposited { amount } => Transfers { balance: s.balance + amount, ..s },
            AccountEvent::TransferSent { amount, .. } => {
                Transfers { balance: s.balance - amount, transfers: s.transfers + 1 }
            }
            AccountEvent::TransferReceived { amount, .. } => {
                Transfers { balance: s.balance + amount, transfers: s.transfers + 1 }
            }
        }
    }
}

fn bank() -> Model {
    Model::builder("DecisionBank")
        .aggregate(Account)
        .aggregate(Customer)
        .aggregate(UsernameClaim)
        .decision(Transfer)
        .decision(Registration)
        .decision(Refund)
        .decision(Payout)
        .view(BalanceView)
        .build()
        .unwrap()
}

fn in_memory() -> InMemory {
    InMemory::new(bank())
}

fn deposited(amount: i64) -> AccountEvent {
    AccountEvent::Deposited { amount }
}

#[story]
fn transfer(amount: i64) -> TransferMoney {
    TransferMoney { from: "a", to: "b", amount }
}
