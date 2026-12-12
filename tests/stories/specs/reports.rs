//! How a story that failed on a driver reads: its report, step by step,
//! with no events section; and how a story writes itself back as its steps.

use super::{crud_bank, open};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::block::StreamRef;
use alchemy_domain_test::driver::{App, AppDriver, Asks, Sends};
use alchemy_domain_test::dynamic::{Check, DynStory, OperationRef, Val};
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::{After, BlackBox, StepStatus, StoryFailure};
use bank_domain::*;
use std::future::ready;
use std::time::Duration;
use todo_service::{AddRejection, AddTodo, Todo};

fn failure(story: &Story<BlackBox, impl Sized, impl Sized>) -> StoryFailure {
    story.outcome_on(&crud_bank()).expect_err("the story fails")
}

/// Sam, opening an account.
#[story]
fn sams_account() -> Story<BlackBox, After<OpenAccount>, CurrentActor> {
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
    assert_snapshot!("a_wrong_reply", failed.to_string());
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
    assert_snapshot!("a_rejection_no_step_asserts", failed.to_string());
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
    assert_snapshot!("a_rejection_no_step_asserts_before_the_next_command", failed.to_string());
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
    assert_snapshot!("a_query_answering_otherwise", failed.to_string());
}

/// A customer's tax id: a query whose answer is never printed.
#[derive(Query)]
#[query(output = Redacted<String>)]
struct TaxId;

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
    assert_snapshot!("a_story_never_prints_a_redacted_answer_but_compares_it", failed.to_string());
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
    assert_snapshot!("a_command_that_dies", failed.to_string());
}

#[test]
#[story]
fn a_clock_on_a_driver_without_one() {
    let failed = Story::new()
        .clock("2026-03-01")
        .provide(CurrentActor::Customer("sam"))
        .when(DepositMoney { account_id: "a-1", amount: 1 })
        .outcome_on(&crud_bank())
        .expect_err("no clock");
    assert_snapshot!("a_clock_on_a_driver_without_one", failed.to_string());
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
    assert_snapshot!("a_story_writes_itself_back_as_its_steps_story", story.to_string());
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
    assert_snapshot!("a_story_writes_itself_back_as_its_steps_dynamic", dynamic.to_string());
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

/// A rejection apart from the command it refuses (after a `when_as`) and a dynamic story's
/// rejections are written by the one printer, as they paste.
#[test]
#[story]
fn a_rejection_after_a_when_as_or_in_a_dynamic_story_writes_itself_back() {
    let typed = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .when_as("w-1", WithdrawMoney { account_id: "a-1", amount: 5 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 0, requested: 5 });
    assert_snapshot!("a_rejection_after_a_when_as_or_in_a_dynamic_story_story", typed.to_string());
    let dynamic = DynStory::black_box()
        .when(Val::new(WithdrawMoney { account_id: "a-1", amount: 5 }))
        .rejected(Val::new(WithdrawRejection::InsufficientFunds { balance: 0, requested: 5 }))
        .when_as("w-2", Val::new(WithdrawMoney { account_id: "a-1", amount: 6 }))
        .rejected(Val::new(WithdrawRejection::InsufficientFunds { balance: 0, requested: 6 }));
    assert_snapshot!(
        "a_rejection_after_a_when_as_or_in_a_dynamic_story_dynamic",
        dynamic.to_string()
    );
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
    assert_snapshot!("a_story_written_back_pastes_and_fails_the_same_way", written.to_string());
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
    let model = InMemory::new(bank().unwrap());
    let failed = written.outcome_on(&model).expect_err("no account is open");
    assert_eq!(failed.step(), 4);
    assert_eq!(pasted.outcome_on(&model).expect_err("the same").to_string(), failed.to_string());
}

/// A pattern of a call's arguments: an amount above this one.
#[derive(Debug)]
struct AmountAbove(i64);

impl Matches<Score> for AmountAbove {
    fn matches(&self, actual: &Score) -> bool {
        actual.amount > self.0
    }
}

/// The steps a story `Verify` prints has are written as it prints them, and so is a call a
/// pattern matches; every other step that looks inside the model is a comment: a `given`, a
/// `then` with a group, a call `call_as` names and its answer, and a check of the state.
#[test]
#[story]
fn a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment() {
    use AccountEvent::*;
    let account = Account::at("a-1");
    let story = Story::new()
        .given(&account, [AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
        .provide(CurrentActor::Customer("sam"))
        .when(DepositMoney { account_id: "a-1", amount: 10 })
        .then(&account, [MoneyDeposited { amount: 10, balance_after: 10 }])
        .then_nothing(&Account::at("a-2"))
        .then(&account, [any_order([MoneyDeposited { amount: 10, balance_after: 10 }])])
        .call(Score { account_id: "a-1", amount: 10 })
        .succeed::<Score>(Scored { risk: 0.5 })
        .fail::<Score>(ScoringUnavailable)
        .call(AmountAbove(5))
        .call_as("big", AmountAbove(5))
        .succeed_as::<Score>("big", Scored { risk: 0.5 })
        .state_is(&account, |state| state.as_open().is_some());
    assert_snapshot!(
        "a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment",
        story.to_string()
    );
    // A dynamic story's look inside the model is a comment, and so is an answer to an operation
    // of a system defined at run time, whatever else the story names.
    let dynamic = DynStory::new()
        .when(Val::new(DepositMoney { account_id: "a-1", amount: 10 }))
        .then_nothing(&StreamRef::aggregate("Account", "a-2"));
    assert_snapshot!(
        "a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment_dynamic",
        dynamic.to_string()
    );
    let answered = DynStory::new()
        .when(Val::new(DepositMoney { account_id: "a-1", amount: 10 }))
        .succeed(&OperationRef::new("Payments", "refund"), Val::new(1_i64));
    assert_snapshot!(
        "a_step_verify_prints_is_code_and_one_it_does_not_is_a_comment_answered",
        answered.to_string()
    );
}
