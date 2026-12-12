use super::{LedgerRow, LedgerStore};
use crate::{Account, AccountState, CurrentActor};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageRequest, Take};
use std::rc::Rc;

/// Which account a ledger query is about.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ForAccount {
    pub account: Str,
}

/// The caller does not own the account it asks about.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotYourAccount {
    pub account: Str,
}

/// One account's movements, for its owner, a page at a time.
#[derive(Debug)]
pub struct AccountMovements;

impl Query for AccountMovements {
    const NAME: &'static str = "AccountMovements";
    type Input = ForAccount;
    type Output = Page<LedgerRow>;
    type Rejection = NotYourAccount;
    type Context = CurrentActor;
}

/// Answers [`AccountMovements`]: checks who asks, then reads the ledger
/// the `Ledger` projection writes.
#[derive(Debug)]
pub struct LedgerMovements {
    pub store: Rc<LedgerStore>,
}

impl AnswersPages<AccountMovements> for LedgerMovements {
    fn take(&self) -> Take {
        Take { default: 2, max: 3 }
    }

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
