//! Queries (upstream's Query.test.ts): read a store a projection wrote, refuse who may not ask,
//! page by cursor with `take` clamped, or answer one result; an unasserted rejection fails.

use super::in_memory;
use crate::opened::opened_by;
use alchemy_domain_test::host::{Host, HostError};
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::query::{AnswersPages, Ask, Page, PageOptions, PageRequest, Query};
use alchemy_domain_test::story::{After, Violation, WhiteBox};
use alchemy_domain_test::{Aggregate, Exit, InMemory, Model, Story, Str, story};
use bank_domain::*;
use std::convert::Infallible;
use std::rc::Rc;

#[story]
fn sam() -> ForAccount {
    ForAccount { account: "sam-1" }
}
#[story]
fn row(seq: u32, amount: u32) -> LedgerRow {
    LedgerRow {
        id: format!("Account/sam-1:{seq}"),
        account: "sam-1",
        kind: MovementKind::Deposit,
        amount: Cents::new(amount),
    }
}

/// A ledger row's amount, as a pattern.
#[derive(Debug)]
struct Amount(u32);
impl Matches<LedgerRow> for Amount {
    fn matches(&self, row: &LedgerRow) -> bool {
        row.amount == Cents::new(self.0)
    }
}

/// Sam's account, opened.
#[story]
fn opened_account() -> Story<WhiteBox> {
    Story::new().given(&Account::at("sam-1"), [opened_by("sam")])
}

/// Sam's account, opened, with these deposits (at least one), by Sam.
#[story]
fn deposits(amounts: &[u32]) -> Story<WhiteBox, After<DepositMoney>, CurrentActor> {
    let account = Account::at("sam-1");
    let mut amounts = amounts.iter().map(|&amount| Cents::new(amount));
    let first = amounts.next().expect("a deposit");
    let mut balance = first.get();
    let mut story = opened_account()
        .provide(CurrentActor::Customer("sam"))
        .when(DepositMoney { account_id: "sam-1", amount: first })
        .then(&account, [AccountEvent::MoneyDeposited { amount: first, balance_after: balance }]);
    for amount in amounts {
        balance += amount;
        story = story
            .when(DepositMoney { account_id: "sam-1", amount })
            .then(&account, [AccountEvent::MoneyDeposited { amount, balance_after: balance }]);
    }
    story
}

/// Upstream: Query.test.ts "reads rows a projection wrote, and refuses who the handler refuses"
#[test]
#[story]
fn reads_rows_a_projection_wrote_and_refuses_who_the_handler_refuses() {
    deposits(&[10, 20])
        .query_rows(AccountMovements, sam(), PageOptions::new(), [Amount(10), Amount(20)])
        .provide(CurrentActor::Customer("kim"))
        .query_rejected(AccountMovements, sam())
        .rejected(NotYourAccount { account: "sam-1" })
        .query_page_rejected(AccountMovements, sam(), PageOptions::new().take(1))
        .rejected(NotYourAccount { account: "sam-1" })
        .check_on(&in_memory());
}

/// Upstream: Query.test.ts "pages by cursor, and clamps take to the declared maximum"
#[test]
#[story]
fn pages_by_cursor_and_clamps_take_to_the_declared_maximum() {
    deposits(&[1, 2, 3, 4, 5])
        // The default page size.
        .query_page(
            AccountMovements,
            sam(),
            PageOptions::new(),
            Page { entries: vec![row(2, 1), row(3, 2)], cursor: Some("Account/sam-1:3") },
        )
        .query_rows(
            AccountMovements,
            sam(),
            PageOptions::new().after("Account/sam-1:3"),
            [Amount(3), Amount(4)],
        )
        // Asking for 10 gets at most 3.
        .query_page_is(AccountMovements, sam(), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3 && page.cursor.as_deref() == Some("Account/sam-1:4"))
                .then_some(())
                .ok_or_else(|| Violation::new(format!("{page:?}")))
        })
        .query_page_is(AccountMovements, sam(), PageOptions::new().take(i64::MIN), |page| {
            (page.entries.len() == 1)
                .then_some(())
                .ok_or_else(|| Violation::new(format!("{} rows", page.entries.len())))
        })
        .query_rows(
            AccountMovements,
            sam(),
            PageOptions::new().after("Account/sam-1:5"),
            [Amount(5)],
        )
        .check_on(&in_memory());
    let take = |take: Option<i64>| {
        take.map_or_else(PageOptions::new, |take| PageOptions::new().take(take)).request(2, 3).take
    };
    assert_eq!([take(None), take(Some(0)), take(Some(2)), take(Some(i64::MAX))], [2, 1, 2, 3]);
    let upstream = (
        <Owners as AnswersPages<Owners>>::DEFAULT_TAKE,
        <Owners as AnswersPages<Owners>>::MAX_TAKE,
    );
    assert_eq!(upstream, (50, 500));
}

/// Movements of at least an amount across every account, scoped to the
/// caller's own.
#[derive(Query)]
#[query(input = Cents, rows = LedgerRow, context = CurrentActor)]
struct LargeMovementsOf;

/// Answers [`LargeMovementsOf`] from the ledger, `DEFAULT` rows a page and `MAX` at most.
struct LargeLedgerRows<const DEFAULT: u32, const MAX: u32> {
    store: Rc<LedgerStore>,
}

impl<const DEFAULT: u32, const MAX: u32> AnswersPages<LargeMovementsOf>
    for LargeLedgerRows<DEFAULT, MAX>
{
    const DEFAULT_TAKE: u32 = DEFAULT;
    const MAX_TAKE: u32 = MAX;

    fn answer_page(
        &self,
        min: &Cents,
        page: &PageRequest,
        ask: &Ask<'_, CurrentActor>,
    ) -> Exit<Page<LedgerRow>, Infallible> {
        let CurrentActor::Customer(caller) = ask.context().clone() else {
            return Exit::Die("no customer asks".into());
        };
        let world = ask.world();
        let owns = |row: &LedgerRow| {
            let account = world.state(&Account::at(&row.account));
            account.as_open().is_some_and(|open| open.customer_id == caller)
        };
        Exit::Success(self.store.page(|row| row.amount >= *min && owns(row), page))
    }
}

/// Each account's owner, one per page: a paged query that holds nothing,
/// and answers itself.
#[derive(Query)]
#[query(input = ForAccount, rows = Str)]
struct Owners;

impl AnswersPages<Owners> for Owners {
    fn answer_page(
        &self,
        input: &ForAccount,
        _: &PageRequest,
        ask: &Ask<'_>,
    ) -> Exit<Page<Str>, Infallible> {
        let account = ask.world().state(&Account::at(&input.account));
        let owner = account.as_open().map(|open| open.owner.clone());
        Exit::Success(Page { entries: owner.into_iter().collect(), cursor: None })
    }
}

#[test]
#[story]
fn a_paged_query_that_holds_nothing_answers_itself() {
    let model = Model::builder("Owners")
        .aggregate(Account)
        .paged_query(Owners, |_| Owners)
        .build()
        .unwrap();
    Story::new()
        .given(&Account::at("sam-1"), [opened_by("sam")])
        .query_rows(Owners, sam(), PageOptions::new(), [Str::from("sam")])
        .check_on(&InMemory::new(model));
}

/// The ledgers, with `LargeMovementsOf` answered `DEFAULT` rows a page and `MAX` at most.
fn ledgers<const DEFAULT: u32, const MAX: u32>() -> InMemory {
    InMemory::new(ledger_model::<DEFAULT, MAX>())
}

/// The ledger's model: accounts and transfers, a projection of their
/// movements, and a paged query of the large ones.
fn ledger_model<const DEFAULT: u32, const MAX: u32>() -> Model {
    Model::builder("Ledgers")
        .aggregate(Account)
        .aggregate(Transfer)
        .projection(|resources| Ledger { store: resources.shared() })
        .paged_query(LargeMovementsOf, |resources| LargeLedgerRows::<DEFAULT, MAX> {
            store: resources.shared(),
        })
        .build()
        .unwrap()
}

/// Upstream: Query.test.ts "a handler scopes a cross-key result to what the caller may see"
#[test]
#[story]
fn a_handler_scopes_a_cross_key_result_to_what_the_caller_may_see() {
    let (sam, kim) = (Account::at("sam-1"), Account::at("kim-1"));
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 },
                AccountEvent::MoneyDeposited { amount: 5, balance_after: 505 },
            ],
        )
        .given(
            &kim,
            [opened_by("kim"), AccountEvent::MoneyDeposited { amount: 700, balance_after: 700 }],
        )
        .provide(CurrentActor::Customer("sam"))
        .query_rows(LargeMovementsOf, Cents::new(100), PageOptions::new(), [row(2, 500)])
        .check_on(&ledgers::<50, 500>());
}

/// Asked through a host without the request context it declares (a host's caller says nothing of
/// it in its type), a query dies, naming it. A story's type refuses it: see `Story::provide`.
#[test]
#[story]
fn a_query_asked_without_its_context_dies() {
    let host = Host::builder(ledger_model::<50, 500>()).build().unwrap();
    let asked = host.query_page(LargeMovementsOf, Cents::new(1), &PageOptions::new());
    let Err(HostError::Defect(defect)) = asked else { panic!("no caller is provided: {asked:?}") };
    assert_eq!(
        defect.to_string(),
        "LargeMovementsOf needs the request context CurrentActor, and was asked without it"
    );
}

#[test]
#[story]
fn a_paged_query_takes_its_page_sizes_from_its_handler() {
    let sam = Account::at("sam-1");
    let history = [
        opened_by("sam"),
        AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 },
        AccountEvent::MoneyDeposited { amount: 5, balance_after: 505 },
    ];
    Story::new()
        .given(&sam, history.clone())
        .provide(CurrentActor::Customer("sam"))
        .query_rows(LargeMovementsOf, Cents::new(1), PageOptions::new(), [row(2, 500)])
        .query_rows(LargeMovementsOf, Cents::new(1), PageOptions::new().take(5), [row(2, 500)])
        .check_on(&ledgers::<1, 1>());
    Story::new()
        .given(&sam, history)
        .provide(CurrentActor::Customer("sam"))
        .query_rows(LargeMovementsOf, Cents::new(1), PageOptions::new(), [row(2, 500), row(3, 5)])
        .check_on(&ledgers::<2, 2>());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "the Ledger projection records each movement; its owner reads them, a page at a time"
#[test]
#[story]
fn the_ledger_projection_records_each_movement_its_owner_reads_them_a_page_at_a_time() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 10_000, balance_after: 10_000 },
            ],
        )
        .provide(CurrentActor::Customer("sam"))
        .when(WithdrawMoney { account_id: "a-1", amount: 2_500 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 2_500, balance_after: 7_500 }])
        .query_rows(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new(),
            [
                LedgerRow {
                    id: "Account/a-1:2",
                    account: "a-1",
                    kind: MovementKind::Deposit,
                    amount: 10_000,
                },
                LedgerRow {
                    id: "Account/a-1:3",
                    account: "a-1",
                    kind: MovementKind::Withdrawal,
                    amount: 2_500,
                },
            ],
        )
        .query_page_is(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().take(1),
            |page| {
                let kinds: Vec<_> = page.entries.iter().map(|row| row.kind).collect();
                (kinds == [MovementKind::Deposit] && page.cursor.is_some())
                    .then_some(())
                    .ok_or_else(|| Violation::new(format!("{page:?}")))
            },
        )
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "the ledger is as private as the account: agents read it, other customers can't"
#[test]
#[story]
fn the_ledger_is_as_private_as_the_account_agents_read_it_other_customers_cant() {
    Story::new()
        .given(
            &Account::at("a-1"),
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 10_000, balance_after: 10_000 },
            ],
        )
        .provide(CurrentActor::Agent("support-7"))
        .query_rows(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new(),
            [Amount(10_000)],
        )
        .provide(CurrentActor::Customer("alex"))
        .query_rejected(AccountMovements, ForAccount { account: "a-1" })
        .rejected(NotYourAccount { account: "a-1" })
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_paged_query_asked_for_one_answer_answers_its_first_page_at_its_default_size() {
    let first = Page { entries: vec![row(2, 1), row(3, 2)], cursor: Some("Account/sam-1:3") };
    deposits(&[1, 2, 3])
        .query(AccountMovements, sam(), first.clone())
        .query_is(AccountMovements, sam(), move |page| {
            (*page == first).then_some(()).ok_or_else(|| Violation::new(format!("{page:?}")))
        })
        .provide(CurrentActor::Customer("kim"))
        .query_rejected(AccountMovements, sam())
        .rejected(NotYourAccount { account: "sam-1" })
        .check_on(&in_memory());
}

/// Upstream: Query.test.ts "answers a single result"
#[test]
#[story]
fn answers_a_single_result() {
    deposits(&[10, 32])
        .query(AccountTotal, sam(), Total { total: 42, movements: 2 })
        .check_on(&in_memory());
}

/// Upstream: Query.test.ts "a story fails on a query rejection no step asserts"
#[test]
#[story]
fn a_story_fails_on_a_query_rejection_no_step_asserts() {
    let failure = opened_account()
        .provide(CurrentActor::Customer("kim"))
        .query_rejected(AccountMovements, sam())
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "the query AccountMovements was rejected with NotYourAccount, which no step asserts"
    );
    assert_eq!(failure.step(), 3);
}

/// Upstream: Query.test.ts "a story shows the rows it expected and the rows it got"
#[test]
#[story]
fn a_story_shows_the_rows_it_expected_and_the_rows_it_got() {
    let failure = deposits(&[10])
        .query_rows(AccountMovements, sam(), PageOptions::new(), [Amount(11)])
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(failure.step(), 5);
    assert_eq!(
        failure.reason(),
        "Query: AccountMovements(ForAccount { account: \"sam-1\" })\n  expected [Amount(11)]\n  actual   [LedgerRow { id: \"Account/sam-1:2\", account: \"sam-1\", kind: Deposit, amount: 10 }]"
    );
    assert_eq!(
        failure.steps()[4].summary,
        "AccountMovements ForAccount { account: \"sam-1\" }: Amount(11)"
    );
}

#[test]
#[story]
fn a_query_step_says_how_the_answer_differs_from_what_it_expects() {
    let rejected = opened_account()
        .provide(CurrentActor::Customer("kim"))
        .query_rows(AccountMovements, sam(), PageOptions::new(), [Amount(1)])
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(
        rejected.reason(),
        "Query: AccountMovements was rejected with NotYourAccount { account: \"sam-1\" }"
    );
    let answered =
        opened_account().query_rejected(AccountTotal, sam()).outcome_on(&in_memory()).unwrap_err();
    assert_eq!(answered.reason(), "Query: expected AccountTotal to be rejected, it answered");
    let unknown = Story::new()
        .query(AccountTotal, sam(), Total { total: 0, movements: 0 })
        .outcome_on(&InMemory::new(Model::builder("Bare").aggregate(Account).build().unwrap()))
        .unwrap_err();
    assert_eq!(unknown.reason(), "Query: AccountTotal is not in the model's `queries`");
}

#[test]
#[story]
fn a_handler_that_dies_fails_the_story_with_its_defect() {
    let failure = Story::new()
        .given(&Account::at("sam-1"), [opened_by("sam")])
        .provide(CurrentActor::Agent("support-7"))
        .query_rows(LargeMovementsOf, Cents::new(1), PageOptions::new(), [row(2, 500)])
        .outcome_on(&ledgers::<50, 500>())
        .expect_err("no customer asks");
    assert_eq!(failure.step(), 3);
    assert_eq!(failure.reason(), "Query: LargeMovementsOf died: no customer asks");
}
