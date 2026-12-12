use super::{
    ChangeOwner, CloseAccount, CreditTransfer, DAILY_LIMIT, DebitTransfer, DepositMoney,
    FreezeAccount, OpenAccount, RecordSettlement, RefundTransfer, WithdrawMoney,
};
use crate::{Cents, CurrentActor};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    AccountOpened {
        customer_id: Str,
        owner: Str,
        tax_id: Redacted<Str>,
    },
    /// An agent reassigned the account to another customer.
    OwnerChanged {
        previous: Str,
        customer_id: Str,
        by: CurrentActor,
    },
    MoneyDeposited {
        amount: Cents,
        balance_after: Int,
    },
    MoneyWithdrawn {
        amount: Cents,
        balance_after: Int,
    },
    AccountFrozen {
        reason: Str,
        by: CurrentActor,
    },
    AccountClosed,
    TransferDebited {
        transfer_id: Str,
        amount: Cents,
        balance_after: Int,
    },
    TransferCredited {
        transfer_id: Str,
        amount: Cents,
        balance_after: Int,
    },
    TransferRefunded {
        transfer_id: Str,
        amount: Cents,
        balance_after: Int,
    },
    /// A refund reached an account that is no longer open.
    RefundStranded {
        transfer_id: Str,
        amount: Cents,
    },
    SettlementReceived {
        settlement_id: Str,
        amount: Cents,
        balance_after: Int,
    },
    /// Money settled on an account that is no longer open: `SettlementRefund` returns it.
    SettlementOnClosedAccount {
        settlement_id: Str,
        amount: Cents,
    },
    /// The roll-up of an account's history (`BringForward`): its whole state.
    BalanceBroughtForward {
        account: AccountState,
    },
}

impl AccountEvent {
    /// The balance a movement of money left the account with: `None` for
    /// an event that moves none.
    #[must_use]
    pub fn balance_after(&self) -> Option<Int> {
        match self {
            AccountEvent::MoneyDeposited { balance_after, .. }
            | AccountEvent::MoneyWithdrawn { balance_after, .. }
            | AccountEvent::TransferDebited { balance_after, .. }
            | AccountEvent::TransferCredited { balance_after, .. }
            | AccountEvent::TransferRefunded { balance_after, .. }
            | AccountEvent::SettlementReceived { balance_after, .. } => Some(*balance_after),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum AccountState {
    #[default]
    Unopened,
    Open(Open),
    Closed,
}

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Open {
    pub customer_id: Str,
    pub owner: Str,
    pub balance: Int,
    /// Why the account is frozen, if it is: money no longer leaves it.
    pub frozen: Option<Str>,
    pub today: Today,
}

/// What an account has withdrawn on one day, for its daily limit.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Today {
    /// The day's first moment.
    pub day: Timestamp,
    pub withdrawn: Int,
}

impl Today {
    /// What was withdrawn on the day of `at`.
    #[must_use]
    pub fn withdrawn_on(&self, at: Timestamp) -> Int {
        if self.day == at.start_of_day() { self.withdrawn } else { Int::new(0) }
    }
}

/// Why a command may not act on an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotOpen,
    NotOwner,
}

impl AccountState {
    /// The open account, if `actor` may act on it (upstream's `mustOwn`): a
    /// customer on their own account only, anyone else on any.
    ///
    /// # Errors
    /// The account is not open, or a customer does not own it.
    pub fn open_for(&self, actor: &CurrentActor) -> Result<&Open, Refusal> {
        match self {
            AccountState::Open(open) => match actor {
                CurrentActor::Customer(customer) if *customer != open.customer_id => {
                    Err(Refusal::NotOwner)
                }
                _ => Ok(open),
            },
            AccountState::Unopened | AccountState::Closed => Err(Refusal::NotOpen),
        }
    }

    /// The account, if it is open.
    #[must_use]
    pub fn as_open(&self) -> Option<&Open> {
        match self {
            AccountState::Open(open) => Some(open),
            AccountState::Unopened | AccountState::Closed => None,
        }
    }

    /// The balance of an open account; nothing otherwise.
    #[must_use]
    pub fn balance(&self) -> Int {
        match self {
            AccountState::Open(open) => open.balance,
            AccountState::Unopened | AccountState::Closed => Int::new(0),
        }
    }
}

impl Open {
    fn apply(&mut self, event: &AccountEvent, at: Timestamp) {
        if let Some(balance) = event.balance_after() {
            self.balance = balance;
        }
        match event {
            AccountEvent::MoneyWithdrawn { amount, .. } => {
                let withdrawn = self.today.withdrawn_on(at) + *amount;
                self.today = Today { day: at.start_of_day(), withdrawn };
            }
            AccountEvent::AccountFrozen { reason, .. } => self.frozen = Some(reason.clone()),
            AccountEvent::OwnerChanged { customer_id, .. } => {
                self.customer_id = customer_id.clone();
            }
            _ => {}
        }
    }
}

#[derive(Debug)]
pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;
    /// What a customer or an agent does, what a transfer does, and what a
    /// payment processor reports.
    type Commands = (
        (OpenAccount, ChangeOwner, DepositMoney, WithdrawMoney, FreezeAccount, CloseAccount),
        (DebitTransfer, CreditTransfer, RefundTransfer),
        RecordSettlement,
    );

    fn evolve(state: AccountState, event: &AccountEvent, envelope: &Envelope<'_>) -> AccountState {
        match (state, event) {
            (_, AccountEvent::AccountOpened { customer_id, owner, .. }) => {
                AccountState::Open(Open {
                    customer_id: customer_id.clone(),
                    owner: owner.clone(),
                    balance: Int::new(0),
                    frozen: None,
                    today: Today { day: envelope.at().start_of_day(), withdrawn: Int::new(0) },
                })
            }
            (_, AccountEvent::AccountClosed) => AccountState::Closed,
            (_, AccountEvent::BalanceBroughtForward { account }) => account.clone(),
            (AccountState::Open(mut open), event) => {
                open.apply(event, envelope.at());
                AccountState::Open(open)
            }
            (state, _) => state,
        }
    }

    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![
            Invariant::new("NeverOverdrawn", |account| account.balance() >= 0),
            Invariant::new("WithinDailyLimit", |account| match account {
                AccountState::Open(open) => open.today.withdrawn <= DAILY_LIMIT,
                AccountState::Unopened | AccountState::Closed => true,
            }),
        ]
    }

    fn transitions() -> Vec<Transition<Self>> {
        vec![
            Transition::new("AClosedAccountStaysClosed", |step| {
                !matches!(step.before(), AccountState::Closed)
                    || matches!(step.after(), AccountState::Closed)
            }),
            Transition::new("AFrozenAccountStaysFrozen", |step| {
                match (step.before(), step.after()) {
                    (AccountState::Open(before), AccountState::Open(after)) => {
                        before.frozen.is_none() || after.frozen.is_some()
                    }
                    _ => true,
                }
            }),
            // Upstream: cloudflare-domain Account.aggregate.ts `MoneyLeavesOnlyByWithdrawalOrTransfer`
            Transition::new("MoneyLeavesOnlyByWithdrawalOrTransfer", |step| {
                match (step.before(), step.after()) {
                    (AccountState::Open(before), AccountState::Open(after)) => {
                        after.balance >= before.balance
                            || step.command::<WithdrawMoney>().is_some()
                            || step.command::<DebitTransfer>().is_some()
                    }
                    _ => true,
                }
            }),
            // Upstream: cloudflare-domain Account.aggregate.ts `OnlyAnAgentChangesTheOwner`
            Transition::new("OnlyAnAgentChangesTheOwner", |step| {
                match (step.before(), step.after()) {
                    (AccountState::Open(before), AccountState::Open(after))
                        if before.customer_id != after.customer_id =>
                    {
                        matches!(CurrentActor::of(step.get()), CurrentActor::Agent(_))
                    }
                    _ => true,
                }
            }),
        ]
    }
}
