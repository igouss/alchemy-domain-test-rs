use super::{Account, AccountEvent, NotOwner, OwnedBy, must_own};
use crate::{Cents, CurrentActor};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::read::{ReadRequest, ValidatesView};

/// What moved money on a statement line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub enum LineKind {
    Deposit,
    Withdrawal,
    TransferIn,
    TransferOut,
    Refund,
    Settlement,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct StatementLine {
    pub kind: LineKind,
    pub amount: Cents,
    pub balance: Int,
}

/// Every movement of money on an account, oldest first, as one kind of line.
/// It keeps the account's owner, who reads it, as agents do.
#[derive(Debug)]
pub struct Statement;

impl View for Statement {
    const NAME: &'static str = "Statement";
    type State = OwnedBy;
    type Event = StatementLine;
    type Context = CurrentActor;
    type Rejection = NotOwner;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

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

impl ValidatesView<Statement> for Statement {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        owner: Option<&OwnedBy>,
    ) -> Result<(), NotOwner> {
        must_own(read.context(), owner.and_then(|owner| owner.customer_id.as_ref()))
    }
}
