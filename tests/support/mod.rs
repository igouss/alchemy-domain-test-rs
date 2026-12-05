//! A small bank: the model the tests tell stories about.
#![allow(dead_code, clippy::enum_variant_names)]

use alchemy_domain_test::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;

// ---------------------------------------------------------------- Account

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AccountEvent {
    AccountOpened { owner: String },
    MoneyDeposited { amount: i64, balance_after: i64 },
    MoneyWithdrawn { amount: i64, balance_after: i64 },
    AccountFlagged { risk: u8 },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountState {
    pub owner: Option<String>,
    pub balance: i64,
    pub flagged: bool,
}

pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;

    fn evolve(mut state: AccountState, event: &AccountEvent) -> AccountState {
        match event {
            AccountEvent::AccountOpened { owner } => state.owner = Some(owner.clone()),
            AccountEvent::MoneyDeposited { balance_after, .. }
            | AccountEvent::MoneyWithdrawn { balance_after, .. } => state.balance = *balance_after,
            AccountEvent::AccountFlagged { .. } => state.flagged = true,
        }
        state
    }

    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![Invariant::new("NeverOverdrawn", |account| {
            account.balance >= 0
        })]
    }

    fn transitions() -> Vec<Transition<AccountState>> {
        vec![Transition::new(
            "AFlaggedAccountStaysFlagged",
            |before, after| !before.flagged || after.flagged,
        )]
    }
}

/// Who sends a command: what a session middleware would provide.
#[derive(Clone, Debug, PartialEq)]
pub enum CurrentActor {
    Customer(String),
    System,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenAccount {
    pub account_id: String,
    pub owner: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AlreadyOpen;

impl Command for OpenAccount {
    type Aggregate = Account;
    type Rejection = AlreadyOpen;
    type Reply = ();
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<OpenAccount> for Account {
    fn decide(
        state: &AccountState,
        command: &OpenAccount,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, AlreadyOpen> {
        match state.owner {
            Some(_) => Err(AlreadyOpen),
            None => Ok(vec![AccountEvent::AccountOpened {
                owner: command.owner.clone(),
            }]),
        }
    }
    fn reply(_: &AccountState, _: &OpenAccount) {}
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DepositMoney {
    pub account_id: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DepositRejection {
    TooLarge { max: i64 },
    AccountFrozen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Balance {
    pub balance: i64,
}

impl Command for DepositMoney {
    type Aggregate = Account;
    type Rejection = DepositRejection;
    type Reply = Balance;
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<DepositMoney> for Account {
    fn decide(
        state: &AccountState,
        command: &DepositMoney,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, DepositRejection> {
        if command.amount > 10_000 {
            return Err(DepositRejection::TooLarge { max: 10_000 });
        }
        if state.flagged {
            return Err(DepositRejection::AccountFrozen);
        }
        Ok(vec![AccountEvent::MoneyDeposited {
            amount: command.amount,
            balance_after: state.balance + command.amount,
        }])
    }
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance {
        Balance {
            balance: state.balance,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WithdrawMoney {
    pub account_id: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WithdrawRejection {
    InsufficientFunds { balance: i64, requested: i64 },
    NotOwner,
}

impl Command for WithdrawMoney {
    type Aggregate = Account;
    type Rejection = WithdrawRejection;
    type Reply = Balance;
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<WithdrawMoney> for Account {
    fn decide(
        state: &AccountState,
        command: &WithdrawMoney,
        cx: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, WithdrawRejection> {
        if let Some(CurrentActor::Customer(customer)) = cx.get::<CurrentActor>()
            && state.owner.as_ref() != Some(customer)
        {
            return Err(WithdrawRejection::NotOwner);
        }
        if command.amount > state.balance {
            return Err(WithdrawRejection::InsufficientFunds {
                balance: state.balance,
                requested: command.amount,
            });
        }
        Ok(vec![AccountEvent::MoneyWithdrawn {
            amount: command.amount,
            balance_after: state.balance - command.amount,
        }])
    }
    fn reply(state: &AccountState, _: &WithdrawMoney) -> Balance {
        Balance {
            balance: state.balance,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlagAccount {
    pub account_id: String,
    pub risk: u8,
}

impl Command for FlagAccount {
    type Aggregate = Account;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        self.account_id.clone()
    }
}

impl Handles<FlagAccount> for Account {
    fn decide(
        state: &AccountState,
        command: &FlagAccount,
        _: &Cx<'_>,
    ) -> Result<Vec<AccountEvent>, Never> {
        Ok(if state.flagged {
            vec![]
        } else {
            vec![AccountEvent::AccountFlagged { risk: command.risk }]
        })
    }
    fn reply(_: &AccountState, _: &FlagAccount) {}
}

// ---------------------------------------------------------------- A view

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub balance: i64,
    pub movements: u32,
}

pub struct AccountSummary;

impl View for AccountSummary {
    const NAME: &'static str = "AccountSummary";
    type State = Summary;
}

impl Folds<Account> for AccountSummary {
    fn fold(mut state: Summary, _: &Ref<Account>, event: &AccountEvent) -> Summary {
        if let AccountEvent::MoneyDeposited { balance_after, .. }
        | AccountEvent::MoneyWithdrawn { balance_after, .. } = event
        {
            state.balance = *balance_after;
            state.movements += 1;
        }
        state
    }
}

// ---------------------------------------------------------------- Fraud screening

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Score {
    pub account_id: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    pub risk: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScoringUnavailable;

impl Operation for Score {
    const SYSTEM: &'static str = "FraudCheck";
    const NAME: &'static str = "score";
    type Output = Scored;
    type Error = ScoringUnavailable;
}

/// Whenever a large withdrawal happens, score it, and flag the account when it looks risky.
pub struct FraudScreening;

impl Policy for FraudScreening {
    const NAME: &'static str = "FraudScreening";
    type Source = Account;

    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyWithdrawn { amount, .. } if *amount >= 1000)
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let AccountEvent::MoneyWithdrawn { amount, .. } = trigger.event else {
            return;
        };
        let account_id = trigger.source.id().to_string();
        if let Ok(scored) = cx
            .call(Score {
                account_id: account_id.clone(),
                amount,
            })
            .await
            && scored.risk > 80
        {
            let _ = cx
                .send(FlagAccount {
                    account_id,
                    risk: scored.risk,
                })
                .await;
        }
    }
}

// ---------------------------------------------------------------- Transfers

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TransferEvent {
    TransferRequested {
        from: String,
        to: String,
        amount: i64,
    },
    TransferCompleted,
    TransferFailed {
        reason: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum TransferState {
    #[default]
    New,
    Pending,
    Completed,
    Failed,
}

pub struct Transfer;

impl Aggregate for Transfer {
    const NAME: &'static str = "Transfer";
    type State = TransferState;
    type Event = TransferEvent;
    fn evolve(_: TransferState, event: &TransferEvent) -> TransferState {
        match event {
            TransferEvent::TransferRequested { .. } => TransferState::Pending,
            TransferEvent::TransferCompleted => TransferState::Completed,
            TransferEvent::TransferFailed { .. } => TransferState::Failed,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RequestTransfer {
    pub transfer_id: String,
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AlreadyRequested;

impl Command for RequestTransfer {
    type Aggregate = Transfer;
    type Rejection = AlreadyRequested;
    type Reply = ();
    fn target(&self) -> String {
        self.transfer_id.clone()
    }
}

impl Handles<RequestTransfer> for Transfer {
    fn decide(
        state: &TransferState,
        command: &RequestTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, AlreadyRequested> {
        match state {
            TransferState::New => Ok(vec![TransferEvent::TransferRequested {
                from: command.from.clone(),
                to: command.to.clone(),
                amount: command.amount,
            }]),
            _ => Err(AlreadyRequested),
        }
    }
    fn reply(_: &TransferState, _: &RequestTransfer) {}
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettleTransfer {
    pub transfer_id: String,
    /// Why it failed; `None` when it completed.
    pub failure: Option<String>,
}

impl Command for SettleTransfer {
    type Aggregate = Transfer;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        self.transfer_id.clone()
    }
}

impl Handles<SettleTransfer> for Transfer {
    fn decide(
        state: &TransferState,
        command: &SettleTransfer,
        _: &Cx<'_>,
    ) -> Result<Vec<TransferEvent>, Never> {
        Ok(match (state, &command.failure) {
            (TransferState::Pending, None) => vec![TransferEvent::TransferCompleted],
            (TransferState::Pending, Some(reason)) => vec![TransferEvent::TransferFailed {
                reason: reason.clone(),
            }],
            _ => vec![],
        })
    }
    fn reply(_: &TransferState, _: &SettleTransfer) {}
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TransferInput {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TransferRefused {
    SourceShort,
    DestinationRefused,
    NotApproved,
}

/// A manager's word on a large transfer.
pub struct Approval;
impl Signal for Approval {
    const NAME: &'static str = "Approval";
    type Value = bool;
}

/// Move money: debit, credit, and refund when the credit fails. Large transfers wait a day for approval.
pub struct ExecuteTransfer;

impl Saga for ExecuteTransfer {
    const NAME: &'static str = "ExecuteTransfer";
    type Input = TransferInput;
    type Output = ();
    type Rejection = TransferRefused;

    async fn run(
        &self,
        cx: Effects,
        key: String,
        input: TransferInput,
    ) -> Result<(), TransferRefused> {
        let cx = cx.with(CurrentActor::System);
        let settle = |failure: Option<&str>| SettleTransfer {
            transfer_id: key.clone(),
            failure: failure.map(str::to_string),
        };
        if input.amount >= 5000
            && cx.wait_for::<Approval>(Duration::from_hours(24)).await != Some(true)
        {
            let _ = cx.send(settle(Some("not approved"))).await;
            return Err(TransferRefused::NotApproved);
        }
        if cx
            .send(WithdrawMoney {
                account_id: input.from.clone(),
                amount: input.amount,
            })
            .await
            .is_err()
        {
            let _ = cx.send(settle(Some("source short"))).await;
            return Err(TransferRefused::SourceShort);
        }
        if cx
            .send(DepositMoney {
                account_id: input.to.clone(),
                amount: input.amount,
            })
            .await
            .is_err()
        {
            // The compensation: put the money back.
            let _ = cx
                .send(DepositMoney {
                    account_id: input.from.clone(),
                    amount: input.amount,
                })
                .await;
            let _ = cx.send(settle(Some("destination refused"))).await;
            return Err(TransferRefused::DestinationRefused);
        }
        let _ = cx.send(settle(None)).await;
        Ok(())
    }
}

/// Whenever a transfer is requested, execute it.
pub struct TransferExecution;

impl Policy for TransferExecution {
    const NAME: &'static str = "TransferExecution";
    type Source = Transfer;

    fn reacts_to(event: &TransferEvent) -> bool {
        matches!(event, TransferEvent::TransferRequested { .. })
    }

    // It awaits nothing, so it returns a future that is already ready.
    fn react(&self, cx: Effects, trigger: Trigger<Transfer>) -> impl Future<Output = ()> {
        if let TransferEvent::TransferRequested { from, to, amount } = trigger.event {
            cx.start::<ExecuteTransfer>(trigger.source.id(), TransferInput { from, to, amount });
        }
        std::future::ready(())
    }
}

// ---------------------------------------------------------------- The model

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
                .iter()
                .all(|(_, state)| *state != TransferState::Pending)
        })
        .sometimes("ATransferCompletes", |bank| {
            bank.instances::<Transfer>()
                .iter()
                .any(|(_, state)| *state == TransferState::Completed)
        })
        .build()
        .expect("the bank is well defined")
}

pub fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}
