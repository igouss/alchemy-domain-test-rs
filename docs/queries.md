Up: [README.md](../README.md)

## Queries

A query answers a question across keys from a store a projection writes. Like a command, it declares its
input, what it answers and what it refuses with (`Query`, upstream's declaration), on a unit type a story names
it by. Its handler is another type, as upstream's `toLayer` is another value: it holds the store it reads,
checks who asks (a service the story provided), then reads, scoped to what the caller may see. It implements
`Answers<Q>`, which answers one result, or `AnswersPages<Q>`, which answers a `Page` of rows at a time; one
handler may answer several queries:

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::{Account, AccountEvent, AccountState, Cents, CurrentActor, ForAccount, Ledger, LedgerRow, LedgerStore, NotYourAccount, Transfer};
# use alchemy_domain_test::query::PageOptions;
# use std::rc::Rc;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use alchemy_domain_test::query::{Page, PageRequest, Take};

// Asked by CurrentActor: asked without it, the query dies. A key left out is its default: `()`, or `Never` for the
// rejection.
#[derive(Debug, Query)]
#[query(input = ForAccount, output = Page<LedgerRow>, rejection = NotYourAccount, context = CurrentActor)]
pub struct AccountMovements;

pub struct LedgerMovements {
    pub store: Rc<LedgerStore>,
}

impl AnswersPages<AccountMovements> for LedgerMovements {
    fn take(&self) -> Take {
        Take { default: 2, max: 3 }   // omit for upstream's 50 and 500
    }

    fn answer_page(&self, input: &ForAccount, page: &PageRequest, ask: &Ask<'_, CurrentActor>) -> Exit<Page<LedgerRow>, NotYourAccount> {
        if let (CurrentActor::Customer(caller), AccountState::Open(open)) =
            (ask.context(), ask.world().state(&Account::at(&input.account)))
            && *caller != open.customer_id
        {
            return Exit::Failure(NotYourAccount { account: input.account.clone() });
        }
        Exit::Success(self.store.page(|row| row.account == input.account, page))
    }
}

let bank = Model::builder("Bank")
#   .aggregate(Account)
#   .aggregate(Transfer)
#   .projection(|r| Ledger { store: r.shared() })
    .paged_query(AccountMovements, |r| LedgerMovements { store: r.shared() })
    .build()?;
# let opened = AccountEvent::AccountOpened { customer_id: "sam".into(), owner: "sam".into(), tax_id: Redacted::new("tax-sam".into()) };
# let deposit = |amount: u32, after: i64| AccountEvent::MoneyDeposited { amount: Cents::new(amount), balance_after: Int::new(after) };
# let sams = || ForAccount { account: "a-1".into() };
# Story::new()
#     .given(&Account::at("a-1"), [opened, deposit(10, 10), deposit(20, 30), deposit(30, 60)])
#     .provide(CurrentActor::Customer("sam".into()))
#     .query_page_is(AccountMovements, sams(), PageOptions::new(), |page| {
#         let amounts: Vec<_> = page.entries.iter().map(|row| row.amount).collect();
#         (amounts == [Cents::new(10), Cents::new(20)]).then_some(()).ok_or_else(|| format!("{page:?}"))
#     })
#     .provide(CurrentActor::Customer("kim".into()))
#     .query_rejected(AccountMovements, sams())
#     .rejected(NotYourAccount { account: "a-1".into() })
#     .check_on(&InMemory::new(bank));
# Ok(())
# }
```

A handler of a query that answers one result implements `Answers<Q>` instead (`fn answer(&self, input, ask) ->
Exit<Output, Rejection>`) and registers with `query(Q, make)`. A handler may be of another crate than its query
(a model answering the queries of a service it is the reference of), and a query that holds nothing may answer
itself (`.query(KnownAccounts, |_| KnownAccounts)`).

- `Ask` reads the model as it stands (`ask.world()`: aggregates, views, streams), the provided services and
  the clock. A paged query gets the page asked for, `take` clamped between 1 and its `max` (its `default`
  when the caller does not say), and answers `Page { entries, cursor }` (`cursor: None` on the last page).
- Page sizes are an option of the implementation, as upstream's `toLayer(build, { take })`: `take` is read
  once from the handler each run builds, so a factory may choose them. <!-- test: tests/bank/queries.rs::a_paged_query_takes_its_page_sizes_from_the_value_each_run_builds --> Upstream declares `paged`; here the
  declaration does too, by its output: a query whose `Output` is a `Page<Row>` is a `PagedQuery`, which only an
  `AnswersPages` handler answers in a model.
- `Exit::Failure` refuses the caller: a `query_rejected` step expects it, and a later `rejected` asserts it;
  unasserted, the story fails `the query X was rejected with R, which no step asserts`. <!-- test: tests/bank/queries.rs::a_story_fails_on_a_query_rejection_no_step_asserts --> `Exit::Die` is a
  defect: the story fails `X died: ..`.
- In a story, views and projections run as events commit, so a query always reads its own writes: upstream's
  `waitsFor` and `atLeast` have nothing to wait for. `waitsFor` is still declared (`Query::waits_for`, with
  `waits.projection::<Ledger>()`, `.view::<V>()`, `.stream::<S>()`), and the model refuses a wait for what it does
  not hold (`Total waits for Ledger, which is not in the Domain`) <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem -->; `atLeast` is not part of the trait.

