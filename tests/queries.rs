//! Queries: upstream's Query.test.ts stories. A query reads a store a
//! projection wrote, checks who asks (a provided service), pages by cursor
//! with `take` clamped to its limits, or answers one result; a rejection no
//! step asserts fails the story.

use alchemy_domain_test::message::Matches;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions, PageRequest, Take};
use alchemy_domain_test::story::{After, Scenario};
use bank_domain::*;
use std::rc::Rc;

fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}
fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}
fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}
fn sam() -> ForAccount {
    ForAccount {
        account: "sam-1".into(),
    }
}
fn customer(name: &str) -> CurrentActor {
    CurrentActor::Customer(name.into())
}
fn row(seq: u32, amount: i64) -> LedgerRow {
    LedgerRow {
        id: format!("Account/sam-1:{seq}"),
        account: "sam-1".into(),
        kind: MovementKind::Deposit,
        amount: amount.into(),
    }
}

/// A ledger row's amount, as a pattern.
#[derive(Debug)]
struct Amount(i64);
impl Matches<LedgerRow> for Amount {
    fn matches(&self, row: &LedgerRow) -> bool {
        row.amount == self.0
    }
}

/// Sam's account, opened.
fn opened_account() -> Scenario {
    story()
        .scenario()
        .given(&Account::at("sam-1"), [opened("sam")])
}

/// Sam's account, opened, with these deposits (at least one).
fn deposits(amounts: &[i64]) -> Scenario<After<DepositMoney>> {
    let account = Account::at("sam-1");
    let (first, rest) = amounts.split_first().expect("a deposit");
    let mut balance = *first;
    let mut scenario = opened_account()
        .when(deposit("sam-1", *first))
        .then(&account, [deposited(*first, balance)]);
    for amount in rest {
        balance += amount;
        scenario = scenario
            .when(deposit("sam-1", *amount))
            .then(&account, [deposited(*amount, balance)]);
    }
    scenario
}

#[test]
fn reads_rows_a_projection_wrote_and_refuses_who_the_handler_refuses() {
    deposits(&[10, 20])
        .provide(customer("sam"))
        .query_rows::<AccountMovements>(sam(), PageOptions::new(), [Amount(10), Amount(20)])
        .provide(customer("kim"))
        .query_rejected::<AccountMovements>(sam())
        .rejected(NotYourAccount {
            account: "sam-1".into(),
        })
        .query_page_rejected::<AccountMovements>(sam(), PageOptions::new().take(1))
        .rejected(NotYourAccount {
            account: "sam-1".into(),
        })
        .check();
}

#[test]
fn pages_by_cursor_and_clamps_take_to_the_declared_maximum() {
    deposits(&[1, 2, 3, 4, 5])
        .provide(customer("sam"))
        // The default page size.
        .query_page::<AccountMovements>(
            sam(),
            PageOptions::new(),
            Page {
                entries: vec![row(2, 1), row(3, 2)],
                cursor: Some("Account/sam-1:3".into()),
            },
        )
        .query_rows::<AccountMovements>(
            sam(),
            PageOptions::new().after("Account/sam-1:3"),
            [Amount(3), Amount(4)],
        )
        // Asking for 10 gets at most 3.
        .query_page_is::<AccountMovements>(sam(), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3 && page.cursor.as_deref() == Some("Account/sam-1:4"))
                .then_some(())
                .ok_or_else(|| format!("{page:?}"))
        })
        .query_page_is::<AccountMovements>(sam(), PageOptions::new().take(i64::MIN), |page| {
            (page.entries.len() == 1)
                .then_some(())
                .ok_or_else(|| format!("{} rows", page.entries.len()))
        })
        .query_rows::<AccountMovements>(
            sam(),
            PageOptions::new().after("Account/sam-1:5"),
            [Amount(5)],
        )
        .check();
    let page = |take| Take { default: 2, max: 3 }.clamp(take);
    assert_eq!(
        [
            page(None),
            page(Some(0)),
            page(Some(2)),
            page(Some(i64::MAX))
        ],
        [2, 1, 2, 3]
    );
    assert_eq!(Take::DEFAULT.clamp(None), 50);
}

/// Movements of at least an amount across every account, scoped to the
/// caller's own, at the page sizes it was built with.
struct LargeMovementsOf {
    store: Rc<LedgerStore>,
    take: Take,
}

impl Query for LargeMovementsOf {
    const NAME: &'static str = "LargeMovementsOf";
    type Input = i64;
    type Output = Page<LedgerRow>;
    type Rejection = Never;
}

impl AnswersPages for LargeMovementsOf {
    type Row = LedgerRow;

    fn take(&self) -> Take {
        self.take
    }

    fn answer_page(
        &self,
        min: &i64,
        page: &PageRequest,
        ask: &Ask<'_>,
    ) -> Exit<Page<LedgerRow>, Never> {
        let caller = match ask.get::<CurrentActor>() {
            Some(CurrentActor::Customer(caller)) => caller.clone(),
            _ => return Exit::Die("no customer asks".into()),
        };
        let world = ask.world();
        let owns = |row: &LedgerRow| {
            world.state(&Account::at(&row.account)).owner.as_ref() == Some(&caller)
        };
        Exit::Success(self.store.page(|row| row.amount >= *min && owns(row), page))
    }
}

/// Each account's owner, one per page: a paged query with nothing to build,
/// registered by its type.
#[derive(Default)]
struct Owners;

impl Query for Owners {
    const NAME: &'static str = "Owners";
    type Input = ForAccount;
    type Output = Page<Str>;
    type Rejection = Never;
}

impl AnswersPages for Owners {
    type Row = Str;

    fn take(&self) -> Take {
        Take { default: 1, max: 1 }
    }

    fn answer_page(
        &self,
        input: &ForAccount,
        _: &PageRequest,
        ask: &Ask<'_>,
    ) -> Exit<Page<Str>, Never> {
        let owner = ask.world().state(&Account::at(&input.account)).owner;
        Exit::Success(Page {
            entries: owner.into_iter().collect(),
            cursor: None,
        })
    }
}

#[test]
fn a_paged_query_with_nothing_to_build_is_registered_by_type() {
    let model = Model::builder("Owners")
        .aggregate::<Account>()
        .paged_query::<Owners>()
        .build()
        .unwrap();
    Story::new(model)
        .scenario()
        .given(&Account::at("sam-1"), [opened("sam")])
        .query_rows::<Owners>(sam(), PageOptions::new(), [Str::from("sam")])
        .check();
}

/// The ledgers, with `LargeMovementsOf` built at these page sizes.
fn ledgers(take: Take) -> Story {
    let model = Model::builder("Ledgers")
        .aggregate::<Account>()
        .aggregate::<Transfer>()
        .projection_with(|resources| Ledger {
            store: resources.shared(),
        })
        .paged_query_with(move |resources| LargeMovementsOf {
            store: resources.shared(),
            take,
        })
        .build()
        .unwrap();
    Story::new(model)
}

#[test]
fn a_handler_scopes_a_cross_key_result_to_what_the_caller_may_see() {
    let (sam, kim) = (Account::at("sam-1"), Account::at("kim-1"));
    ledgers(Take::DEFAULT)
        .scenario()
        .given(
            &sam,
            [opened("sam"), deposited(500, 500), deposited(5, 505)],
        )
        .given(&kim, [opened("kim"), deposited(700, 700)])
        .provide(customer("sam"))
        .query_rows::<LargeMovementsOf>(100, PageOptions::new(), [row(2, 500)])
        .check();
}

#[test]
fn a_paged_query_takes_its_page_sizes_from_the_value_each_run_builds() {
    let sam = Account::at("sam-1");
    let history = [opened("sam"), deposited(500, 500), deposited(5, 505)];
    ledgers(Take { default: 1, max: 1 })
        .scenario()
        .given(&sam, history.clone())
        .provide(customer("sam"))
        .query_rows::<LargeMovementsOf>(1, PageOptions::new(), [row(2, 500)])
        .query_rows::<LargeMovementsOf>(1, PageOptions::new().take(5), [row(2, 500)])
        .check();
    ledgers(Take { default: 2, max: 2 })
        .scenario()
        .given(&sam, history)
        .provide(customer("sam"))
        .query_rows::<LargeMovementsOf>(1, PageOptions::new(), [row(2, 500), row(3, 5)])
        .check();
}

#[test]
fn a_paged_query_asked_for_one_answer_answers_its_first_page_at_its_default_size() {
    let first = Page {
        entries: vec![row(2, 1), row(3, 2)],
        cursor: Some("Account/sam-1:3".into()),
    };
    deposits(&[1, 2, 3])
        .provide(customer("sam"))
        .query::<AccountMovements>(sam(), first.clone())
        .query_is::<AccountMovements>(sam(), move |page| {
            (*page == first)
                .then_some(())
                .ok_or_else(|| format!("{page:?}"))
        })
        .provide(customer("kim"))
        .query_rejected::<AccountMovements>(sam())
        .rejected(NotYourAccount {
            account: "sam-1".into(),
        })
        .check();
}

#[test]
fn answers_a_single_result() {
    deposits(&[10, 32])
        .query::<AccountTotal>(
            sam(),
            Total {
                total: 42.into(),
                movements: 2,
            },
        )
        .check();
}

#[test]
fn a_story_fails_on_a_query_rejection_no_step_asserts() {
    let failure = opened_account()
        .provide(customer("kim"))
        .query_rejected::<AccountMovements>(sam())
        .outcome()
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "the query AccountMovements was rejected with NotYourAccount, which no step asserts"
    );
    assert_eq!(failure.step(), 3);
}

#[test]
fn a_story_shows_the_rows_it_expected_and_the_rows_it_got() {
    let failure = deposits(&[10])
        .provide(customer("sam"))
        .query_rows::<AccountMovements>(sam(), PageOptions::new(), [Amount(11)])
        .outcome()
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
fn a_query_step_says_how_the_answer_differs_from_what_it_expects() {
    let rejected = opened_account()
        .provide(customer("kim"))
        .query_rows::<AccountMovements>(sam(), PageOptions::new(), [Amount(1)])
        .outcome()
        .unwrap_err();
    assert_eq!(
        rejected.reason(),
        "Query: AccountMovements was rejected with NotYourAccount { account: \"sam-1\" }"
    );
    let answered = opened_account()
        .query_rejected::<AccountTotal>(sam())
        .outcome()
        .unwrap_err();
    assert_eq!(
        answered.reason(),
        "Query: expected AccountTotal to be rejected, it answered"
    );
    let unknown = Story::new(
        Model::builder("Bare")
            .aggregate::<Account>()
            .build()
            .unwrap(),
    )
    .scenario()
    .query::<AccountTotal>(
        sam(),
        Total {
            total: 0.into(),
            movements: 0,
        },
    )
    .outcome()
    .unwrap_err();
    assert_eq!(
        unknown.reason(),
        "Query: AccountTotal is not in the model's `queries`"
    );
}
