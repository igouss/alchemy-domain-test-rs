use crate::Cents;
use alchemy_domain_test::query::{Page, PageRequest};
use alchemy_domain_test::{Message, Str};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// One money movement on an account, as the ledger table stores it.
#[derive(Clone, Debug, PartialEq, Eq, Message)]
pub struct LedgerRow {
    /// `stream:seq` (and `:route`): the input it came from, so a replay upserts the same row.
    pub id: String,
    /// The account the money moved on, by id.
    pub account: Str,
    /// What moved the money, and which way.
    pub kind: MovementKind,
    /// How much moved, in cents.
    pub amount: Cents,
}

/// What moved money on a ledger row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub enum MovementKind {
    /// Money paid in by a deposit.
    Deposit,
    /// Money taken out by a withdrawal.
    Withdrawal,
    /// A requested transfer, on its source account.
    TransferOut,
    /// A requested transfer, on its destination account.
    TransferIn,
}

/// Where the ledger lives: a table outside the model, standing in for a
/// database. Each run of the bank has its own, in its `Resources`: the
/// `Ledger` projection writes it, the queries read it, and a story's
/// `resource` step checks it.
#[derive(Debug, Default)]
pub struct LedgerStore(RefCell<BTreeMap<String, LedgerRow>>);

impl LedgerStore {
    /// Write rows by id: a row written again replaces itself.
    pub fn upsert(&self, row: LedgerRow) {
        self.0.borrow_mut().insert(row.id.clone(), row);
    }

    /// Remove a row, if there is one.
    pub fn remove(&self, id: &str) {
        self.0.borrow_mut().remove(id);
    }

    /// Every row, by id.
    #[must_use]
    pub fn rows(&self) -> Vec<LedgerRow> {
        self.0.borrow().values().cloned().collect()
    }

    /// A page of the rows that pass `keep`, by id: keyset paging, the cursor
    /// being the last row's id while more rows follow.
    #[must_use]
    pub fn page(&self, keep: impl Fn(&LedgerRow) -> bool, page: &PageRequest) -> Page<LedgerRow> {
        let table = self.0.borrow();
        let rows: Vec<&LedgerRow> = table
            .values()
            .filter(|row| keep(row) && page.after.as_ref().is_none_or(|after| row.id > *after))
            .collect();
        let take = usize::try_from(page.take).unwrap_or(usize::MAX);
        let entries: Vec<LedgerRow> = rows.iter().take(take).map(|row| (*row).clone()).collect();
        let cursor =
            (rows.len() > take).then(|| entries.last().map(|row| row.id.clone())).flatten();
        Page { entries, cursor }
    }

    /// One account's rows, by id.
    #[must_use]
    pub fn for_account(&self, account: &Str) -> Vec<LedgerRow> {
        self.0.borrow().values().filter(|row| row.account == *account).cloned().collect()
    }
}
