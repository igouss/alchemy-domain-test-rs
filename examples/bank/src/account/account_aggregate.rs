use super::{
    ChangeOwner, CloseAccount, CreditTransfer, DAILY_LIMIT, DebitTransfer, DepositMoney,
    FreezeAccount, OpenAccount, RecordSettlement, RefundTransfer, WithdrawMoney,
};
use crate::{Cents, CurrentActor};
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::{
    Aggregate, Block, Envelope, Invariant, Message, Redacted, Timestamp, rule,
};

/// What happened to an account: every fact `Account` records.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    /// A customer opened the account, for themselves.
    AccountOpened {
        /// The customer who opened it, and so owns it.
        customer_id: String,
        /// The holder's name, as the account shows it: `ForgetOwner` blanks it.
        owner: String,
        /// The holder's tax id, never printed in a report.
        tax_id: Redacted<String>,
    },
    /// An agent reassigned the account to another customer.
    OwnerChanged {
        /// The customer who owned it before.
        previous: String,
        /// The customer who owns it now.
        customer_id: String,
        /// The agent who reassigned it.
        by: CurrentActor,
    },
    /// Money was paid in by `DepositMoney`.
    MoneyDeposited {
        /// How much was paid in, in cents.
        amount: Cents,
        /// The account's balance once the deposit applied, in cents.
        balance_after: i64,
    },
    /// Money was taken out by `WithdrawMoney`: it counts toward the day's limit.
    MoneyWithdrawn {
        /// How much was taken out, in cents.
        amount: Cents,
        /// The account's balance once the withdrawal applied, in cents.
        balance_after: i64,
    },
    /// The account was frozen: money no longer leaves it.
    AccountFrozen {
        /// Why it was frozen: every later refusal of money out repeats it.
        reason: String,
        /// Who froze it: its owner, an agent, or the bank itself (`FraudReview`).
        by: CurrentActor,
    },
    /// The account was closed, empty: a closed account never reopens.
    AccountClosed,
    /// A transfer took its amount out of this account, its source.
    TransferDebited {
        /// The transfer that took the money.
        transfer_id: String,
        /// How much left the account, in cents.
        amount: Cents,
        /// The account's balance once the debit applied, in cents.
        balance_after: i64,
    },
    /// A transfer paid its amount into this account, its destination.
    TransferCredited {
        /// The transfer that paid the money in.
        transfer_id: String,
        /// How much arrived, in cents.
        amount: Cents,
        /// The account's balance once the credit applied, in cents.
        balance_after: i64,
    },
    /// A transfer whose credit failed paid its debit back to this account, its source.
    TransferRefunded {
        /// The transfer whose debit was paid back.
        transfer_id: String,
        /// How much came back, in cents.
        amount: Cents,
        /// The account's balance once the refund applied, in cents.
        balance_after: i64,
    },
    /// A refund reached an account that is no longer open.
    RefundStranded {
        /// The transfer whose debit could not be paid back.
        transfer_id: String,
        /// How much could not be paid back, in cents.
        amount: Cents,
    },
    /// A payment processor settled money on the open account.
    SettlementReceived {
        /// The processor's id of the settlement.
        settlement_id: String,
        /// How much settled, in cents.
        amount: Cents,
        /// The account's balance once the settlement applied, in cents.
        balance_after: i64,
    },
    /// Money settled on an account that is no longer open: `SettlementRefund` returns it.
    SettlementOnClosedAccount {
        /// The processor's id of the settlement, which `SettlementRefund` refunds.
        settlement_id: String,
        /// How much settled, in cents, to be paid back.
        amount: Cents,
    },
    /// The roll-up of an account's history (`BringForward`): its whole state.
    BalanceBroughtForward {
        /// The account's state at the roll-up: what folding the history before it came to.
        account: AccountState,
    },
}

impl AccountEvent {
    /// The balance a movement of money left the account with: `None` for
    /// an event that moves none.
    #[must_use]
    pub fn balance_after(&self) -> Option<i64> {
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

/// Where an account is in its life: never opened, open, or closed.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum AccountState {
    /// No `AccountOpened` yet: the state of every account id at first.
    #[default]
    Unopened,
    /// Open, with its owner, its balance and what limits money leaving it.
    Open(Open),
    /// Closed: money still arriving is stranded or refunded, and it never reopens.
    Closed,
}

/// An open account: who owns it, what it holds, and what limits money leaving it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Open {
    /// The customer who owns it: who opened it, or whom an agent reassigned it to.
    pub customer_id: String,
    /// The holder's name, as the account shows it.
    pub owner: String,
    /// What the account holds, in cents: the rules keep it from going below zero.
    pub balance: i64,
    /// Why the account is frozen, if it is: money no longer leaves it.
    pub frozen: Option<String>,
    /// What it has withdrawn today, against `DAILY_LIMIT`.
    pub today: Today,
}

/// What an account has withdrawn on one day, for its daily limit.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Today {
    /// The day's first moment.
    pub day: Timestamp,
    /// How much was withdrawn on `day`, in cents.
    pub withdrawn: i64,
}

impl Today {
    /// What was withdrawn on the day of `at`.
    #[must_use]
    pub fn withdrawn_on(&self, at: Timestamp) -> i64 {
        if self.day == at.start_of_day() { self.withdrawn } else { 0 }
    }
}

/// Why a command may not act on an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The account is unopened or closed.
    NotOpen,
    /// A customer acts on an account another customer owns.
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
    pub fn balance(&self) -> i64 {
        match self {
            AccountState::Open(open) => open.balance,
            AccountState::Unopened | AccountState::Closed => 0,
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
                self.customer_id.clone_from(customer_id);
            }
            _ => {}
        }
    }
}

/// A bank account: it holds a customer's money, and decides every deposit, withdrawal,
/// transfer leg and settlement on it.
#[derive(Debug, Block)]
pub struct Account;

impl Aggregate for Account {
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
                    balance: 0,
                    frozen: None,
                    today: Today { day: envelope.at().start_of_day(), withdrawn: 0 },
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
            Invariant::new("NeverOverdrawn", rule!(|account| account.balance() >= 0)),
            Invariant::new(
                "WithinDailyLimit",
                rule!(|account| match account {
                    AccountState::Open(open) => open.today.withdrawn <= DAILY_LIMIT,
                    AccountState::Unopened | AccountState::Closed => true,
                }),
            ),
        ]
    }

    fn transitions() -> Vec<Transition<Self>> {
        vec![
            Transition::new(
                "AClosedAccountStaysClosed",
                rule!(|step| {
                    !matches!(step.before(), AccountState::Closed)
                        || matches!(step.after(), AccountState::Closed)
                }),
            ),
            Transition::new(
                "AFrozenAccountStaysFrozen",
                rule!(|step| {
                    match (step.before(), step.after()) {
                        (AccountState::Open(before), AccountState::Open(after)) => {
                            before.frozen.is_none() || after.frozen.is_some()
                        }
                        _ => true,
                    }
                }),
            ),
            // Upstream: cloudflare-domain Account.aggregate.ts `MoneyLeavesOnlyByWithdrawalOrTransfer`
            Transition::new(
                "MoneyLeavesOnlyByWithdrawalOrTransfer",
                rule!(|step| {
                    match (step.before(), step.after()) {
                        (AccountState::Open(before), AccountState::Open(after)) => {
                            after.balance >= before.balance
                                || step.command::<WithdrawMoney>().is_some()
                                || step.command::<DebitTransfer>().is_some()
                        }
                        _ => true,
                    }
                }),
            ),
            // Upstream: cloudflare-domain Account.aggregate.ts `OnlyAnAgentChangesTheOwner`
            Transition::new(
                "OnlyAnAgentChangesTheOwner",
                rule!(|step| {
                    match (step.before(), step.after()) {
                        (AccountState::Open(before), AccountState::Open(after))
                            if before.customer_id != after.customer_id =>
                        {
                            step.events().iter().any(|event| {
                                matches!(
                                    event,
                                    AccountEvent::OwnerChanged { by: CurrentActor::Agent(_), .. }
                                )
                            })
                        }
                        _ => true,
                    }
                }),
            ),
        ]
    }
}
