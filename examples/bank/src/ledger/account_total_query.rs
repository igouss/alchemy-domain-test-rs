use super::{ForAccount, LedgerStore};
use alchemy_domain_test::prelude::*;
use std::rc::Rc;

/// What an account's movements add up to.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Total {
    pub total: Int,
    pub movements: usize,
}

/// One account's total: a query with a single result.
#[derive(Debug)]
pub struct AccountTotal;

impl Query for AccountTotal {
    const NAME: &'static str = "AccountTotal";
    type Input = ForAccount;
    type Output = Total;
    type Rejection = Never;
    type Context = ();
}

/// Answers [`AccountTotal`] from the ledger the `Ledger` projection writes.
#[derive(Debug)]
pub struct LedgerTotals {
    pub store: Rc<LedgerStore>,
}

impl Answers<AccountTotal> for LedgerTotals {
    fn answer(&self, input: &ForAccount, _: &Ask<'_>) -> Exit<Total, Never> {
        let rows = self.store.for_account(&input.account);
        Exit::Success(Total {
            total: rows.iter().map(|row| row.amount.get()).sum(),
            movements: rows.len(),
        })
    }
}
