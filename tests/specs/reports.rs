//! How a failed spec reads: a story's report, step by step, with no
//! events section; and how a spec writes itself back as its steps.

use super::todos::AddTodo;
use super::{at, balance, crud_bank, customer, deposit, of, open, withdraw};
use alchemy_domain_test::dynamic::{Check, DynSpec, Val};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::{StepStatus, StoryFailure};
use bank_domain::*;
use std::time::Duration;

fn failure(spec: &Spec<impl Sized>) -> StoryFailure {
    spec.outcome_on(&crud_bank()).expect_err("the spec fails")
}

#[test]
fn a_wrong_reply() {
    let failed = failure(
        &Spec::new()
            .setup(open("a-1", "sam"))
            .when(deposit("a-1", 100))
            .replied(balance(999)),
    );
    assert_eq!(
        failed.message(),
        [
            "Replied: expected Balance { balance: 999 }, got Balance { balance: 100 }",
            "",
            "  ✓ 1 Setup      OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> }",
            "  ✓ 2 When       DepositMoney { account_id: \"a-1\", amount: 100 }",
            "  ✗ 3 Replied    expected Balance { balance: 999 }",
            "                 got      Balance { balance: 100 }",
        ]
        .join("\n")
    );
    assert_eq!(failed.step(), 3);
    assert_eq!(
        failed
            .steps()
            .iter()
            .map(|step| step.status)
            .collect::<Vec<_>>(),
        [StepStatus::Passed, StepStatus::Passed, StepStatus::Failed]
    );
    assert_eq!(failed.events(), Vec::<(String, Vec<String>)>::new());
}

#[test]
fn a_rejection_no_step_asserts() {
    let failed = failure(
        &Spec::new().when(withdraw("a-1", 50)).query::<AccountTotal>(
            of("a-1"),
            Total {
                total: 0.into(),
                movements: 0,
            },
        ),
    );
    assert_eq!(
        failed.message(),
        [
            "the command was rejected with InsufficientFunds, which no step asserts",
            "",
            "  ✗ 1 When       WithdrawMoney { account_id: \"a-1\", amount: 50 }",
            "                 rejected InsufficientFunds { balance: 0, requested: 50 }",
            "    2 Query      AccountTotal ForAccount { account: \"a-1\" }: Total { total: 0, movements: 0 }",
        ]
        .join("\n")
    );
    // As the last step too.
    let failed = failure(&Spec::new().when(withdraw("a-1", 50)));
    assert_eq!(failed.step(), 1);
    // And a rejection the step expects that is another.
    let failed = failure(
        &Spec::new()
            .when(withdraw("a-1", 50))
            .rejected(WithdrawRejection::NotOwner),
    );
    assert_eq!(
        failed.reason(),
        "Rejected: expected NotOwner, got InsufficientFunds { balance: 0, requested: 50 }"
    );
    // A command accepted where a rejection is expected.
    let failed = failure(
        &Spec::new()
            .when(deposit("a-1", 50))
            .rejected(DepositRejection::AccountFrozen),
    );
    assert_eq!(
        failed.reason(),
        "Rejected: expected a rejection, the command was accepted"
    );
}

#[test]
fn a_setup_rejected() {
    let failed = failure(
        &Spec::new()
            .setup(open("a-1", "sam"))
            .setup(open("a-1", "kim"))
            .when(deposit("a-1", 1))
            .replied(balance(1)),
    );
    assert_eq!(
        failed.message(),
        [
            "Setup: OpenAccount was rejected with AlreadyOpen",
            "",
            "  ✓ 1 Setup      OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> }",
            "  ✗ 2 Setup      expected accepted",
            "                 got      rejected AlreadyOpen",
            "    3 When       DepositMoney { account_id: \"a-1\", amount: 1 }",
            "    4 Replied    Balance { balance: 1 }",
        ]
        .join("\n")
    );
}

#[test]
fn a_query_answering_otherwise() {
    let failed = failure(
        &Spec::new()
            .setup(deposit("a-1", 100))
            .query::<AccountTotal>(
                of("a-1"),
                Total {
                    total: 50.into(),
                    movements: 1,
                },
            ),
    );
    assert_eq!(
        failed.message(),
        [
            "Query: AccountTotal(ForAccount { account: \"a-1\" })",
            "  expected Total { total: 50, movements: 1 }",
            "  actual   Total { total: 100, movements: 1 }",
            "",
            "  ✓ 1 Setup      DepositMoney { account_id: \"a-1\", amount: 100 }",
            "  ✗ 2 Query      AccountTotal(ForAccount { account: \"a-1\" }): expected Total { total: 50, movements: 1 }",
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
}

#[test]
fn a_report_never_prints_a_redacted_value_but_compares_it() {
    let app = DriverBuilder::new(|| ())
        .query::<TaxId>(|(), (), _| Exit::Success(Redacted::new("123-45-6789".to_string())))
        .build()
        .expect("one handler");
    Spec::new()
        .query::<TaxId>((), Redacted::new("123-45-6789".to_string()))
        .check_on(&app);
    let spec = Spec::new().query::<TaxId>((), Redacted::new("987-65-4321".to_string()));
    let failed = spec.outcome_on(&app).expect_err("another tax id");
    assert_eq!(
        failed.message(),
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
    let printed = format!("{failed}\n{spec}");
    assert!(
        !printed.contains("123-45") && !printed.contains("987-65"),
        "{printed}"
    );
}

#[test]
fn a_handler_that_dies() {
    let app = DriverBuilder::new(|| ())
        .command::<AddTodo>(|(), _, _| Exit::Die(Defect::new("the database is gone")))
        .build()
        .expect("one handler");
    let failed = Spec::new()
        .when(super::todos::add("t-1", "milk"))
        .outcome_on(&app)
        .expect_err("it died");
    assert_eq!(
        failed.message(),
        [
            "When: AddTodo died: the database is gone",
            "",
            "  ✗ 1 When       AddTodo { id: \"t-1\", title: \"milk\" }",
        ]
        .join("\n")
    );
}

#[test]
fn a_clock_on_a_driver_without_one() {
    let failed = Spec::new()
        .clock(at("2026-03-01"))
        .when(deposit("a-1", 1))
        .outcome_on(&crud_bank())
        .expect_err("no clock");
    assert_eq!(
        failed.message(),
        [
            "Clock: the driver has no handler that sets the clock",
            "",
            "  ✗ 1 Clock      2026-03-01T00:00:00.000Z",
            "    2 When       DepositMoney { account_id: \"a-1\", amount: 1 }",
        ]
        .join("\n")
    );
}

#[test]
fn a_spec_writes_itself_back_as_its_steps() {
    let spec = Spec::new()
        .provide(customer("sam"))
        .clock(at("2026-03-01"))
        .advance(Duration::from_secs(90))
        .setup(open("a-1", "sam"))
        .when(withdraw("a-1", 5))
        .rejected(WithdrawRejection::InsufficientFunds {
            balance: 0.into(),
            requested: 5.into(),
        })
        .query::<AccountTotal>(
            of("a-1"),
            Total {
                total: 0.into(),
                movements: 0,
            },
        )
        .query_rows::<AccountMovements>(
            of("a-1"),
            PageOptions::new().after("x").take(2),
            [] as [LedgerRow; 0],
        )
        .query_is::<AccountTotal>(of("a-1"), |_| Ok(()))
        .query_page_rejected::<AccountMovements>(of("a-2"), PageOptions::new())
        .rejected(NotYourAccount {
            account: "a-2".into(),
        });
    assert_eq!(
        spec.to_string(),
        [
            "Spec::new()",
            "    .provide(Customer(\"sam\"))",
            "    .clock(Timestamp::parse(\"2026-03-01T00:00:00.000Z\").unwrap())",
            "    .advance(Duration::from_millis(90000))",
            "    .setup(OpenAccount { account_id: \"a-1\", owner: \"sam\", tax_id: <redacted> })",
            "    .when(WithdrawMoney { account_id: \"a-1\", amount: 5 })",
            "    .rejected(InsufficientFunds { balance: 0, requested: 5 })",
            "    .query::<AccountTotal>(ForAccount { account: \"a-1\" }, Total { total: 0, movements: 0 })",
            "    .query_rows::<AccountMovements>(ForAccount { account: \"a-1\" }, PageOptions::new().after(\"x\").take(2), [])",
            "    .query_is::<AccountTotal>(ForAccount { account: \"a-1\" }, /* a check */)",
            "    .query_page_rejected::<AccountMovements>(ForAccount { account: \"a-2\" }, PageOptions::new())",
            "    .rejected(NotYourAccount { account: \"a-2\" })",
        ]
        .join("\n")
    );
    let dynamic = DynSpec::new()
        .provide("actor", "sam")
        .when(Val::new(deposit("a-1", 1)))
        .query(
            "Total",
            Val::new(of("a-1")),
            PageOptions::new(),
            Check::equals(Val::new(1_i64)),
        )
        .query_rows::<LedgerRow>(
            "Movements",
            Val::new(of("a-1")),
            PageOptions::new().take(1),
            [Check::holds(|_| true)],
        );
    assert_eq!(
        dynamic.to_string(),
        [
            "DynSpec::new()",
            "    .provide(\"actor\", \"sam\")",
            "    .when(DepositMoney { account_id: \"a-1\", amount: 1 })",
            "    .query(\"Total\", ForAccount { account: \"a-1\" }, PageOptions::new(), Check::equals(1))",
            "    .query_rows::<LedgerRow>(\"Movements\", ForAccount { account: \"a-1\" }, PageOptions::new().take(1), [/* a check */])",
        ]
        .join("\n")
    );
}
