//! How a story that failed on a driver reads: its report, step by step,
//! with no events section; and how a story writes itself back as its steps.

use super::{crud_bank, open};
use alchemy_domain_test::driver::{App, AppDriver, Asks, Sends};
use alchemy_domain_test::dynamic::{Check, DynStory, Val};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::{After, BlackBox, StepStatus, StoryFailure};
use bank_domain::*;
use std::future::ready;
use std::time::Duration;
use todo_service::{AddRejection, AddTodo, Todo};

fn failure(story: &Story<BlackBox, impl Sized>) -> StoryFailure {
    story.outcome_on(&crud_bank()).expect_err("the story fails")
}

/// Sam, opening an account.
#[story]
fn sams_account() -> Story<BlackBox, After<OpenAccount>> {
    Story::new().provide(CurrentActor::Customer("sam")).when(open("a-1", "sam"))
}

#[test]
#[story]
fn a_wrong_reply() {
    let failed = failure(
        &sams_account()
            .when(DepositMoney { account_id: "a-1", amount: 100 })
            .replied(Balance { balance: 999 }),
    );
    assert_eq!(
        failed.to_string(),
        [
            "Replied: expected Balance { balance: 999 }, got Balance { balance: 100 }",
            "",
            "  ✓ 1 Provide    CurrentActor",
            "  ✓ 2 When       OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> }",
            "  ✓ 3 When       DepositMoney { account_id: \"a-1\", amount: 100 }",
            "  ✗ 4 Replied    expected Balance { balance: 999 }",
            "                 got      Balance { balance: 100 }",
        ]
        .join("\n")
    );
    assert_eq!(failed.step(), 4);
    assert_eq!(
        failed.steps().iter().map(|step| step.status).collect::<Vec<_>>(),
        [StepStatus::Passed, StepStatus::Passed, StepStatus::Passed, StepStatus::Failed]
    );
    assert_eq!(failed.events(), []);
}

#[test]
#[story]
fn a_rejection_no_step_asserts() {
    let failed =
        failure(&sams_account().when(WithdrawMoney { account_id: "a-1", amount: 50 }).query(
            AccountTotal,
            ForAccount { account: "a-1" },
            Total { total: 0, movements: 0 },
        ));
    assert_eq!(
        failed.to_string(),
        [
            "the command was rejected with InsufficientFunds, which no step asserts",
            "",
            "  ✓ 1 Provide    CurrentActor",
            "  ✓ 2 When       OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> }",
            "  ✗ 3 When       WithdrawMoney { account_id: \"a-1\", amount: 50 }",
            "                 rejected InsufficientFunds { balance: 0, requested: 50 }",
            "    4 Query      AccountTotal ForAccount { account: \"a-1\" }: Total { total: 0, movements: 0 }",
        ]
        .join("\n")
    );
    // As the last step too.
    let failed = failure(&sams_account().when(WithdrawMoney { account_id: "a-1", amount: 50 }));
    assert_eq!(failed.step(), 3);
    // And a rejection the step expects that is another.
    let failed = failure(
        &sams_account()
            .when(WithdrawMoney { account_id: "a-1", amount: 50 })
            .rejected(WithdrawRejection::NotOwner),
    );
    assert_eq!(
        failed.reason(),
        "Rejected: expected NotOwner, got InsufficientFunds { balance: 0, requested: 50 }"
    );
    // A command accepted where a rejection is expected.
    let failed = failure(
        &sams_account()
            .when(DepositMoney { account_id: "a-1", amount: 50 })
            .rejected(DepositRejection::NotOwner),
    );
    assert_eq!(failed.reason(), "Rejected: expected a rejection, the command was accepted");
}

#[test]
#[story]
fn a_rejection_no_step_asserts_before_the_next_command() {
    let failed = failure(
        &sams_account()
            .when(open("a-1", "kim"))
            .when(DepositMoney { account_id: "a-1", amount: 1 })
            .replied(Balance { balance: 1 }),
    );
    assert_eq!(
        failed.to_string(),
        [
            "the command was rejected with AlreadyOpen, which no step asserts",
            "",
            "  ✓ 1 Provide    CurrentActor",
            "  ✓ 2 When       OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> }",
            "  ✗ 3 When       OpenAccount { account_id: \"a-1\", owner: \"kim\", tax_id: <redacted> }",
            "                 rejected AlreadyOpen",
            "    4 When       DepositMoney { account_id: \"a-1\", amount: 1 }",
            "    5 Replied    Balance { balance: 1 }",
        ]
        .join("\n")
    );
}

#[test]
#[story]
fn a_query_answering_otherwise() {
    let failed =
        failure(&sams_account().when(DepositMoney { account_id: "a-1", amount: 100 }).query(
            AccountTotal,
            ForAccount { account: "a-1" },
            Total { total: 50, movements: 1 },
        ));
    assert_eq!(
        failed.to_string(),
        [
            "Query: AccountTotal(ForAccount { account: \"a-1\" })",
            "  expected Total { total: 50, movements: 1 }",
            "  actual   Total { total: 100, movements: 1 }",
            "",
            "  ✓ 1 Provide    CurrentActor",
            "  ✓ 2 When       OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> }",
            "  ✓ 3 When       DepositMoney { account_id: \"a-1\", amount: 100 }",
            "  ✗ 4 Query      AccountTotal(ForAccount { account: \"a-1\" }): expected Total { total: 50, movements: 1 }",
            "                                                              got      Total { total: 100, movements: 1 }",
        ]
        .join("\n")
    );
}

/// A customer's tax id: a query whose answer is never printed.
struct TaxId;

impl Query for TaxId {
    const NAME: &'static str = "TaxId";
    type Input = ();
    type Output = Redacted<String>;
    type Rejection = Never;
    type Context = ();
}

/// An app that answers one customer's tax id.
struct TaxOffice;

impl App for TaxOffice {
    type Config = ();
    type Commands = ();
    type Queries = (TaxId,);

    fn start((): &()) -> impl Future<Output = Result<TaxOffice, Defect>> {
        ready(Ok(TaxOffice))
    }
}

impl Asks<TaxId> for TaxOffice {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Redacted<String>, Never>> {
        ready(Exit::Success(Redacted::new("123-45-6789".to_string())))
    }
}

/// An app whose database is gone when it adds a todo.
struct Gone;

impl App for Gone {
    type Config = ();
    type Commands = (AddTodo,);
    type Queries = ();

    fn start((): &()) -> impl Future<Output = Result<Gone, Defect>> {
        ready(Ok(Gone))
    }
}

impl Sends<AddTodo> for Gone {
    fn send(&mut self, _: AddTodo, _: &Services) -> impl Future<Output = Exit<Todo, AddRejection>> {
        ready(Exit::Die(Defect::new("the database is gone")))
    }
}

#[test]
#[story]
fn a_story_never_prints_a_redacted_answer_but_compares_it() {
    let app = AppDriver::<TaxOffice>::default();
    Story::new().query(TaxId, (), Redacted::new("123-45-6789".to_string())).check_on(&app);
    let story = Story::new().query(TaxId, (), Redacted::new("987-65-4321".to_string()));
    let failed = story.outcome_on(&app).expect_err("another tax id");
    assert_eq!(
        failed.to_string(),
        [
            "Query: TaxId(())",
            "  expected <redacted>",
            "  actual   <redacted>",
            "",
            "  ✗ 1 Query      TaxId(()): expected <redacted>",
            "                            got      <redacted>",
        ]
        .join("\n")
    );
    let printed = format!("{failed}\n{story}");
    assert!(!printed.contains("123-45") && !printed.contains("987-65"), "{printed}");
}

#[test]
#[story]
fn a_command_that_dies() {
    let app = AppDriver::<Gone>::default();
    let failed = Story::new()
        .when(todo_service::AddTodo { id: "t-1", title: "milk" })
        .outcome_on(&app)
        .expect_err("it died");
    assert_eq!(
        failed.to_string(),
        [
            "When: AddTodo died: the database is gone",
            "",
            "  ✗ 1 When       AddTodo { id: \"t-1\", title: \"milk\" }",
        ]
        .join("\n")
    );
}

#[test]
#[story]
fn a_clock_on_a_driver_without_one() {
    let failed = Story::new()
        .clock("2026-03-01")
        .when(DepositMoney { account_id: "a-1", amount: 1 })
        .outcome_on(&crud_bank())
        .expect_err("no clock");
    assert_eq!(
        failed.to_string(),
        [
            "Clock: the driver does not control its clock: it cannot set it",
            "",
            "  ✗ 1 Clock      2026-03-01T00:00:00.000Z",
            "    2 When       DepositMoney { account_id: \"a-1\", amount: 1 }",
        ]
        .join("\n")
    );
}

#[test]
#[story]
fn a_story_writes_itself_back_as_its_steps() {
    let story = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .clock("2026-03-01")
        .advance(Duration::from_secs(90))
        .when(open("a-1", "sam"))
        .when(WithdrawMoney { account_id: "a-1", amount: 5 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 0, requested: 5 })
        .query(AccountTotal, ForAccount { account: "a-1" }, Total { total: 0, movements: 0 })
        .query_rows(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().after("x").take(2),
            [] as [LedgerRow; 0],
        )
        .query_is(AccountTotal, ForAccount { account: "a-1" }, |_| Ok(()))
        .query_page_rejected(AccountMovements, ForAccount { account: "a-2" }, PageOptions::new())
        .rejected(NotYourAccount { account: "a-2" });
    assert_eq!(
        story.to_string(),
        [
            "Story::new()",
            "    .provide(Customer(\"sam\"))",
            "    .clock(\"2026-03-01T00:00:00.000Z\")",
            "    .advance(Duration::from_secs(90))",
            "    .when(OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> })",
            "    .when(WithdrawMoney { account_id: \"a-1\", amount: 5 })",
            "    .rejected(InsufficientFunds { balance: 0, requested: 5 })",
            "    .query(AccountTotal, ForAccount { account: \"a-1\" }, Total { total: 0, movements: 0 })",
            "    .query_rows(AccountMovements, ForAccount { account: \"a-1\" }, PageOptions::new().after(\"x\").take(2), [] as [LedgerRow; 0])",
            "    .query_is(AccountTotal, ForAccount { account: \"a-1\" }, /* a check */)",
            "    .query_page_rejected(AccountMovements, ForAccount { account: \"a-2\" }, PageOptions::new())",
            "    .rejected(NotYourAccount { account: \"a-2\" })",
        ]
        .join("\n")
    );
    let dynamic = DynStory::black_box()
        .provide("actor", "sam")
        .when(Val::new(DepositMoney { account_id: "a-1", amount: 1 }))
        .query(
            "Total",
            Val::new(ForAccount { account: "a-1" }),
            PageOptions::new(),
            Check::equals(Val::new(1_i64)),
        )
        .query_rows::<LedgerRow>(
            "Movements",
            Val::new(ForAccount { account: "a-1" }),
            PageOptions::new().take(1),
            [Check::holds(|_| true)],
        );
    assert_eq!(
        dynamic.to_string(),
        [
            "DynStory::black_box()",
            "    .provide(\"actor\", \"sam\")",
            "    .when(Val::new(DepositMoney { account_id: \"a-1\", amount: 1 }))",
            "    .query(\"Total\", Val::new(ForAccount { account: \"a-1\" }), PageOptions::new(), Check::equals(Val::new(1)))",
            "    .query_rows::<LedgerRow>(\"Movements\", Val::new(ForAccount { account: \"a-1\" }), PageOptions::new().take(1), [/* a check */])",
        ]
        .join("\n")
    );
    // Its first four lines, pasted, are the dynamic story they print.
    let pasted = DynStory::black_box()
        .provide("actor", "sam")
        .when(Val::new(DepositMoney { account_id: "a-1", amount: 1 }))
        .query(
            "Total",
            Val::new(ForAccount { account: "a-1" }),
            PageOptions::new(),
            Check::equals(Val::new(1)),
        );
    assert!(dynamic.to_string().starts_with(&pasted.to_string()), "{pasted}");
}

#[test]
#[story]
fn a_story_written_back_pastes_and_fails_the_same_way() {
    use CurrentActor::Customer;
    let written = Story::new()
        .with(|story| story.provide(CurrentActor::Customer("sam")).clock("2026-03-01"))
        .advance(Duration::from_secs(90))
        .when_as("deposit-1", DepositMoney { account_id: "a-1", amount: 100 })
        .replied(Balance { balance: 100 })
        .query_rows(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().take(2),
            [] as [LedgerRow; 0],
        );
    assert_eq!(
        written.to_string(),
        [
            "Story::new()",
            "    .provide(Customer(\"sam\"))",
            "    .clock(\"2026-03-01T00:00:00.000Z\")",
            "    .advance(Duration::from_secs(90))",
            "    .when_as(\"deposit-1\", DepositMoney { account_id: \"a-1\", amount: 100 })",
            "    .replied(Balance { balance: 100 })",
            "    .query_rows(AccountMovements, ForAccount { account: \"a-1\" }, PageOptions::new().take(2), [] as [LedgerRow; 0])",
        ]
        .join("\n")
    );
    // Every line, pasted: the same story, which fails the same way.
    let pasted = Story::new()
        .provide(Customer("sam"))
        .clock("2026-03-01T00:00:00.000Z")
        .advance(Duration::from_secs(90))
        .when_as("deposit-1", DepositMoney { account_id: "a-1", amount: 100 })
        .replied(Balance { balance: 100 })
        .query_rows(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().take(2),
            [] as [LedgerRow; 0],
        );
    assert_eq!(pasted.to_string(), written.to_string());
    let model = InMemory::new(bank());
    let failed = written.outcome_on(&model).expect_err("no account is open");
    assert_eq!(failed.step(), 4);
    assert_eq!(pasted.outcome_on(&model).expect_err("the same").to_string(), failed.to_string());
}
