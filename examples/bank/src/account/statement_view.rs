use super::{Account, AccountEvent};
use crate::Cents;
use alchemy_domain_test::prelude::*;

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
#[derive(Debug)]
pub struct Statement;

impl View for Statement {
    const NAME: &'static str = "Statement";
    type State = ();
    type Event = StatementLine;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Statement {
    fn emit(fold: &Fold<'_, Account>, (): &(), (): &()) -> Vec<StatementLine> {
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
