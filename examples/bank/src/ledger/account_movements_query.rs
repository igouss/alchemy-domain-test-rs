use super::{LedgerRow, LedgerStore};
use crate::{Account, AccountState, CurrentActor};
use alchemy_domain_test::query::{AnswersPages, Ask, Page, PageRequest, Query};
use alchemy_domain_test::{Aggregate, Exit, Message};
use std::rc::Rc;

/// Which account a ledger query is about.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ForAccount {
    /// The account to read the ledger of, by id.
    pub account: String,
}

/// The caller does not own the account it asks about.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotYourAccount {
    /// The account the caller asked about, by id.
    pub account: String,
}

/// One account's movements, for its owner, a page at a time.
#[derive(Debug, Query)]
#[query(
    input = ForAccount,
    rows = LedgerRow,
    context = CurrentActor,
    rejection = NotYourAccount,
)]
pub struct AccountMovements;

/// Answers [`AccountMovements`]: checks who asks, then reads the ledger
/// the `Ledger` projection writes.
#[derive(Debug)]
pub struct LedgerMovements {
    /// The ledger table it reads: the one the `Ledger` projection writes.
    pub store: Rc<LedgerStore>,
}

impl AnswersPages<AccountMovements> for LedgerMovements {
    const DEFAULT_TAKE: u32 = 2;
    const MAX_TAKE: u32 = 3;

    fn answer_page(
        &self,
        input: &ForAccount,
        page: &PageRequest,
        ask: &Ask<'_, CurrentActor>,
    ) -> Exit<Page<LedgerRow>, NotYourAccount> {
        // What a trace of the query shows: the page size asked for, never
        // which account, nor its rows.
        ask.annotate("query.take", page.take);
        if let (CurrentActor::Customer(caller), AccountState::Open(open)) =
            (ask.context(), ask.world().state(&Account::at(&input.account)))
            && *caller != open.customer_id
        {
            return Exit::Failure(NotYourAccount { account: input.account.clone() });
        }
        Exit::Success(self.store.page(|row| row.account == input.account, page))
    }
}
