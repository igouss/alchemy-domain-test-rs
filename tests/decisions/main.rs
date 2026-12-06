//! Decisions: a command decided against several aggregate instances at once
//! (upstream's `Domain.Decision`, DecisionApi.test.ts and decision-model.ts).
//! The `DecisionBank` model the topics share is here, with the helpers that
//! write its events; a block only one topic uses is in that topic's file.

mod deciding;
mod definition;
mod instances;
mod scheduling;
mod verifying;

use alchemy_domain_test::prelude::*;

// ------------------------------------------------------------ accounts

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    Deposited { amount: i64 },
    TransferSent { to: String, amount: i64 },
    TransferReceived { from: String, amount: i64 },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Balance {
    pub balance: i64,
}

#[derive(Debug)]
pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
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
        vec![Invariant::new("NeverOverdrawn", |account| {
            account.balance >= 0
        })]
    }
}

/// A command one aggregate decides, next to the ones decisions decide.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Deposit {
    pub account: String,
    pub amount: i64,
}

impl Command for Deposit {
    const NAME: &'static str = "Deposit";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Deposit> for Account {
    fn target(command: &Deposit) -> String {
        command.account.clone()
    }
    fn decide(_: &Balance, cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Never> {
        Ok(vec![AccountEvent::Deposited { amount: cmd.amount }])
    }
    fn reply(_: &Balance, _: &Deposit) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct InsufficientFunds {
    pub balance: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct TransferMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Command for TransferMoney {
    const NAME: &'static str = "TransferMoney";
    type Rejection = InsufficientFunds;
    type Reply = Balance;
}

/// Takes from one account what it gives the other.
#[derive(Debug)]
pub struct Transfer;

impl Decision for Transfer {
    const NAME: &'static str = "TransferMoney";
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
        from.record(AccountEvent::TransferSent {
            to: cmd.to.clone(),
            amount: cmd.amount,
        });
        to.record(AccountEvent::TransferReceived {
            from: cmd.from.clone(),
            amount: cmd.amount,
        });
        Ok(())
    }
    fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
        from.state().clone()
    }
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new("MoneyIsConserved", |step| {
            let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
            total(step.after()) == total(step.before())
        })]
    }
}

// ------------------------------------------------------------ unique usernames

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum CustomerState {
    #[default]
    New,
    Registered {
        name: String,
        username: String,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CustomerEvent {
    CustomerRegistered { name: String, username: String },
}

/// An aggregate that only folds: a decision records on it.
#[derive(Debug)]
pub struct Customer;

impl Aggregate for Customer {
    const NAME: &'static str = "Customer";
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = ();
    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        let CustomerEvent::CustomerRegistered { name, username } = event;
        CustomerState::Registered {
            name: name.clone(),
            username: username.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum ClaimState {
    #[default]
    Free,
    Claimed {
        customer: String,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ClaimEvent {
    UsernameClaimed { customer: String },
}

#[derive(Debug)]
pub struct UsernameClaim;

impl Aggregate for UsernameClaim {
    const NAME: &'static str = "UsernameClaim";
    type State = ClaimState;
    type Event = ClaimEvent;
    type Commands = ();
    fn evolve(_: ClaimState, event: &ClaimEvent, _: &Envelope<'_>) -> ClaimState {
        let ClaimEvent::UsernameClaimed { customer } = event;
        ClaimState::Claimed {
            customer: customer.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum RegistrationRejection {
    AlreadyRegistered,
    UsernameTaken,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RegisterCustomer {
    pub customer: String,
    pub name: String,
    pub username: String,
}

impl Command for RegisterCustomer {
    const NAME: &'static str = "RegisterCustomer";
    type Rejection = RegistrationRejection;
    type Reply = ();
}

/// Registers a customer and claims their username, or neither.
#[derive(Debug)]
pub struct Registration;

impl Decision for Registration {
    const NAME: &'static str = "RegisterCustomer";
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
        claim.record(ClaimEvent::UsernameClaimed {
            customer: cmd.customer.clone(),
        });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &RegisterCustomer) {}
}

// ------------------------------------------------------------ a decide that reads who sends

/// Who is sending: provided by the caller.
#[derive(Debug)]
pub struct CurrentActor {
    pub account: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotOwner;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RefundMoney {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

impl Command for RefundMoney {
    const NAME: &'static str = "RefundMoney";
    type Rejection = NotOwner;
    type Reply = ();
}

#[derive(Debug)]
pub struct Refund;

impl Decision for Refund {
    const NAME: &'static str = "RefundMoney";
    type Command = RefundMoney;
    type Reads = (Slot<Account>, Slot<Account>);
    fn reads(cmd: &RefundMoney) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &RefundMoney,
        cx: &Cx<'_>,
    ) -> Result<(), NotOwner> {
        if cx
            .get::<CurrentActor>()
            .is_none_or(|actor| actor.account != cmd.from)
        {
            return Err(NotOwner);
        }
        from.record(AccountEvent::TransferSent {
            to: cmd.to.clone(),
            amount: cmd.amount,
        });
        to.record(AccountEvent::TransferReceived {
            from: cmd.from.clone(),
            amount: cmd.amount,
        });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &RefundMoney) {}
}

// ------------------------------------------------------------ several instances under one name

#[derive(Clone, Debug, PartialEq, Message)]
pub struct PayOut {
    pub from: String,
    pub to: Vec<String>,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct PaidOut {
    pub balance: i64,
    pub paid: Vec<i64>,
}

impl Command for PayOut {
    const NAME: &'static str = "PayOut";
    type Rejection = InsufficientFunds;
    type Reply = PaidOut;
}

/// Pays as many accounts as the command names.
#[derive(Debug)]
pub struct Payout;

impl Decision for Payout {
    const NAME: &'static str = "PayOut";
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
            from.record(AccountEvent::TransferSent {
                to: to.id().to_string(),
                amount: cmd.amount,
            });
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
pub struct Transfers {
    pub balance: i64,
    pub transfers: u32,
}

/// Folds what decisions record, like any other event.
#[derive(Debug)]
pub struct BalanceView;

impl View for BalanceView {
    const NAME: &'static str = "Balance";
    type State = Transfers;
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for BalanceView {
    fn fold(s: Transfers, fold: &Fold<'_, Account>) -> Transfers {
        match fold.event {
            AccountEvent::Deposited { amount } => Transfers {
                balance: s.balance + amount,
                ..s
            },
            AccountEvent::TransferSent { amount, .. } => Transfers {
                balance: s.balance - amount,
                transfers: s.transfers + 1,
            },
            AccountEvent::TransferReceived { amount, .. } => Transfers {
                balance: s.balance + amount,
                transfers: s.transfers + 1,
            },
        }
    }
}

fn bank() -> Model {
    Model::builder("DecisionBank")
        .aggregate::<Account>()
        .aggregate::<Customer>()
        .aggregate::<UsernameClaim>()
        .decision::<Transfer>()
        .decision::<Registration>()
        .decision::<Refund>()
        .decision::<Payout>()
        .view::<BalanceView>()
        .build()
        .unwrap()
}

fn story() -> Story {
    Story::new(bank())
}

fn deposited(amount: i64) -> AccountEvent {
    AccountEvent::Deposited { amount }
}

fn sent(to: &str, amount: i64) -> AccountEvent {
    AccountEvent::TransferSent {
        to: to.into(),
        amount,
    }
}

fn received(from: &str, amount: i64) -> AccountEvent {
    AccountEvent::TransferReceived {
        from: from.into(),
        amount,
    }
}

fn transfer(amount: i64) -> TransferMoney {
    TransferMoney {
        from: "a".into(),
        to: "b".into(),
        amount,
    }
}
