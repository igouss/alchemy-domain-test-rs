use super::{ForAccount, LedgerStore};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::{Exit, Int, Message};
use std::convert::Infallible;
use std::rc::Rc;

/// What an account's movements add up to.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Total {
    /// The sum of the amounts of the account's movements, in cents, whichever way each moved.
    pub total: Int,
    /// How many movements the ledger holds for the account.
    pub movements: usize,
}

/// One account's total: a query with a single result.
#[derive(Debug, Query)]
#[query(input = ForAccount, output = Total)]
pub struct AccountTotal;

/// Answers [`AccountTotal`] from the ledger the `Ledger` projection writes.
#[derive(Debug)]
pub struct LedgerTotals {
    /// The ledger table it reads: the one the `Ledger` projection writes.
    pub store: Rc<LedgerStore>,
}

impl Answers<AccountTotal> for LedgerTotals {
    fn answer(&self, input: &ForAccount, _: &Ask<'_>) -> Exit<Total, Infallible> {
        let rows = self.store.for_account(&input.account);
        Exit::Success(Total {
            total: rows.iter().map(|row| row.amount.get()).sum(),
            movements: rows.len(),
        })
    }
}
