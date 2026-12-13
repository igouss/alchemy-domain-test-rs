use crate::account::{Account, AccountEvent};
use alchemy_domain_test::{Fold, Folds, Int, Message, Str, View};

/// A day's money out of an account above which its activity is reviewed.
pub const REVIEW_THRESHOLD: Int = Int::new(50_000);

/// Money out of an account on one day.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Outflow {
    /// The day, as `2026-01-01`.
    pub day: Str,
    /// What left the account that day by withdrawals and transfer debits, in cents.
    pub total: Int,
}

/// An account's money out on a day crossed [`REVIEW_THRESHOLD`].
#[derive(Clone, Debug, PartialEq, Message)]
pub struct DailyOutflowExceeded {
    /// The day it crossed, as `2026-01-01`.
    pub day: Str,
    /// What had left the account that day once it crossed, in cents.
    pub total: Int,
}

/// Money out of each account per day. It emits when the day's total
/// crosses the threshold, so split withdrawals are caught too.
#[derive(Debug, View)]
#[view(state = Outflow, event = DailyOutflowExceeded, sources(Account))]
pub struct DailyOutflow;

impl Folds<Account> for DailyOutflow {
    fn fold(outflow: Outflow, fold: &Fold<'_, Account>) -> Outflow {
        let (AccountEvent::MoneyWithdrawn { amount, .. }
        | AccountEvent::TransferDebited { amount, .. }) = fold.event
        else {
            return outflow;
        };
        let at = fold.envelope.at().to_iso();
        let day = Str::from(&at[..10]);
        let before = if outflow.day == day { outflow.total } else { Int::default() };
        Outflow { day, total: before + *amount }
    }

    fn emit(_: &Fold<'_, Account>, before: &Outflow, after: &Outflow) -> Vec<DailyOutflowExceeded> {
        if before.total < REVIEW_THRESHOLD && after.total >= REVIEW_THRESHOLD {
            vec![DailyOutflowExceeded { day: after.day.clone(), total: after.total }]
        } else {
            vec![]
        }
    }
}
