use super::{Account, AccountEvent, NotOwner, OwnedBy, must_own};
use crate::{Cents, CurrentActor};
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::{Fold, Folds, Int, Message, View};

/// What moved money on a statement line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub enum LineKind {
    /// Money paid in by `DepositMoney`.
    Deposit,
    /// Money taken out by `WithdrawMoney`.
    Withdrawal,
    /// A transfer's amount paid into the account, its destination.
    TransferIn,
    /// A transfer's amount taken out of the account, its source.
    TransferOut,
    /// A failed transfer's debit paid back to the account.
    Refund,
    /// Money a payment processor settled on the account.
    Settlement,
}

/// One movement of money on an account, as `Statement` emits it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct StatementLine {
    /// What moved the money.
    pub kind: LineKind,
    /// How much moved, in cents.
    pub amount: Cents,
    /// The account's balance after the movement, in cents.
    pub balance: Int,
}

/// Every movement of money on an account, oldest first, as one kind of line.
/// It keeps the account's owner, who reads it, as agents do.
#[derive(Debug, View)]
#[view(
    state = OwnedBy,
    event = StatementLine,
    sources(Account),
    context = CurrentActor,
    rejection = NotOwner,
)]
pub struct Statement;

impl Folds<Account> for Statement {
    fn fold(owner: OwnedBy, fold: &Fold<'_, Account>) -> OwnedBy {
        owner.after(fold.event)
    }

    fn emit(fold: &Fold<'_, Account>, _: &OwnedBy, _: &OwnedBy) -> Vec<StatementLine> {
        let (kind, amount, balance) = match fold.event {
            AccountEvent::MoneyDeposited { amount, balance_after } => {
                (LineKind::Deposit, amount, balance_after)
            }
            AccountEvent::MoneyWithdrawn { amount, balance_after } => {
                (LineKind::Withdrawal, amount, balance_after)
            }
            AccountEvent::TransferCredited { amount, balance_after, .. } => {
                (LineKind::TransferIn, amount, balance_after)
            }
            AccountEvent::TransferDebited { amount, balance_after, .. } => {
                (LineKind::TransferOut, amount, balance_after)
            }
            AccountEvent::TransferRefunded { amount, balance_after, .. } => {
                (LineKind::Refund, amount, balance_after)
            }
            AccountEvent::SettlementReceived { amount, balance_after, .. } => {
                (LineKind::Settlement, amount, balance_after)
            }
            _ => return vec![],
        };
        vec![StatementLine { kind, amount: *amount, balance: *balance }]
    }
}

impl Validates<Statement> for Statement {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        owner: Option<&OwnedBy>,
    ) -> Result<(), NotOwner> {
        must_own(read.context(), owner.and_then(|owner| owner.customer_id.as_ref()))
    }
}
