Up: [README.md](../README.md)

## Queries

A query answers a question across keys from a store a projection writes. Like a command, it declares its
input, what it answers and what it refuses with (`Query`, upstream's declaration), on a unit type a story names
it by. Its handler is another type, as upstream's `toLayer` is another value: it holds the store it reads,
checks who asks (a service the story provided), then reads, scoped to what the caller may see. It implements
`Answers<Q>`, which answers one result, or `AnswersPages<Q>`, which answers a `Page` of rows at a time; one
handler may answer several queries: <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->

```rust
# use alchemy_domain_test::prelude::*;
# use std::convert::Infallible;
# use bank_domain::{Account, AccountEvent, AccountState, Cents, CurrentActor, ForAccount, Ledger, LedgerRow, LedgerStore, NotYourAccount, Transfer};
# use alchemy_domain_test::query::{AnswersPages, Ask, PageOptions, Query};
# use std::rc::Rc;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use alchemy_domain_test::query::{Page, PageRequest};

// Asked by CurrentActor. A key left out is its default: `()`, or `Infallible` for the rejection.
#[derive(Debug, Query)]
#[query(input = ForAccount, rows = LedgerRow, rejection = NotYourAccount, context = CurrentActor)]
pub struct AccountMovements;

pub struct LedgerMovements {
    pub store: Rc<LedgerStore>,
}

impl AnswersPages<AccountMovements> for LedgerMovements {
    const DEFAULT_TAKE: u32 = 2;   // omit for upstream's 50
    const MAX_TAKE: u32 = 3;       // omit for upstream's 500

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
#         (amounts == [Cents::new(10), Cents::new(20)]).then_some(()).ok_or_else(|| format!("{page:?}").into())
#     })
#     .provide(CurrentActor::Customer("kim".into()))
#     .query_rejected(AccountMovements, sams())
#     .rejected(NotYourAccount { account: "a-1".into() })
#     .check_on(&InMemory::new(bank));
# Ok(())
# }
```


A query's handler reads the model as it stands, scoped to what the caller may see: it is the security boundary
of a cross-key read. <!-- test: tests/bank/queries.rs::a_handler_scopes_a_cross_key_result_to_what_the_caller_may_see --> Its refusal is an outcome a story accounts for: `query_rejected` expects it and
`rejected` asserts it, and one no step asserts fails the story. <!-- test: tests/bank/queries.rs::a_story_fails_on_a_query_rejection_no_step_asserts --> A handler that dies fails it with its
defect. <!-- test: tests/bank/queries.rs::a_handler_that_dies_fails_the_story_with_its_defect --> As a command's, a query's request context is checked by the compiler in a story, and
at run time by a host, whose caller's context is only known then. <!-- test: tests/bank/queries.rs::a_query_asked_without_its_context_dies -->

In a story, views and projections run as events commit, so a query always reads its own writes, and upstream's
`waitsFor` and `atLeast` have nothing to wait for: `waitsFor` is declared, and the model refuses a wait for
what it does not hold. <!-- test: tests/bank/asks.rs::a_query_reads_the_view_and_stream_a_command_just_wrote_and_the_story_clock --> <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem -->
