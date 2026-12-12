//! One story, two banks: a CRUD service over tables and the event-sourced model in memory both
//! hold what a client does and sees.

use super::{crud_bank, model_bank, open};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::driver::Driver;
use alchemy_domain_test::dynamic::{DynStory, Halt};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use alchemy_domain_test::story::{AsProvided, BlackBox, Probe, Violation};
use bank_domain::*;
use std::cell::Cell;
use std::rc::Rc;

#[story]
fn row(seq: u32, amount: u32) -> LedgerRow {
    LedgerRow {
        id: format!("Account/a-1:{seq}"),
        account: "a-1",
        kind: MovementKind::Deposit,
        amount: Cents::new(amount),
    }
}

#[story]
fn deposits_add_up_to_the_balance() -> Story<BlackBox, (), CurrentActor> {
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .replied(Balance { balance: 100 })
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .replied(Balance { balance: 150 })
        .when(DepositMoney { account_id: "a-1", amount: 20_000 })
        .rejected(DepositRejection::TooLarge { max: 10_000 })
        .query(AccountTotal, ForAccount { account: "a-1" }, Total { total: 150, movements: 2 })
}

#[story]
fn only_the_owner_withdraws_and_never_beyond_the_balance() -> Story<BlackBox, (), CurrentActor> {
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 2000 })
        .when(WithdrawMoney { account_id: "a-1", amount: 1500 })
        .replied(Balance { balance: 500 })
        .when(WithdrawMoney { account_id: "a-1", amount: 600 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 500, requested: 600 })
        .provide(CurrentActor::Customer("kim"))
        .when(WithdrawMoney { account_id: "a-1", amount: 1 })
        .rejected(WithdrawRejection::NotOwner)
}

#[story]
fn the_owner_pages_through_the_movements() -> Story<BlackBox, (), CurrentActor> {
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 10 })
        .when(DepositMoney { account_id: "a-1", amount: 20 })
        .when(DepositMoney { account_id: "a-1", amount: 30 })
        // Two a page by default.
        .query_rows(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new(),
            [row(2, 10), row(3, 20)],
        )
        .query_page(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().after("Account/a-1:3"),
            Page { entries: vec![row(4, 30)], cursor: None },
        )
        // Three at most.
        .query_page_is(
            AccountMovements,
            ForAccount { account: "a-1" },
            PageOptions::new().take(10),
            |page| {
                (page.entries.len() == 3)
                    .then_some(())
                    .ok_or_else(|| format!("{} rows", page.entries.len()))
            },
        )
        .provide(CurrentActor::Customer("kim"))
        .query_rejected(AccountMovements, ForAccount { account: "a-1" })
        .rejected(NotYourAccount { account: "a-1" })
}

#[test]
fn the_crud_bank_holds_every_story() {
    let bank = crud_bank();
    deposits_add_up_to_the_balance().check_on(&bank);
    only_the_owner_withdraws_and_never_beyond_the_balance().check_on(&bank);
    the_owner_pages_through_the_movements().check_on(&bank);
}

#[test]
fn the_event_sourced_bank_holds_the_same_stories() {
    let bank = model_bank();
    deposits_add_up_to_the_balance().check_on(&bank);
    only_the_owner_withdraws_and_never_beyond_the_balance().check_on(&bank);
    the_owner_pages_through_the_movements().check_on(&bank);
}

#[test]
#[story]
fn the_model_in_memory_moves_its_clock_only_forward() {
    Story::new()
        .clock("2026-02-01")
        .advance(std::time::Duration::from_secs(60))
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 1 })
        .replied(Balance { balance: 1 })
        .check_on(&model_bank());
    let failed = Story::new()
        .clock("2026-02-01")
        .clock("2026-01-15")
        .outcome_on(&model_bank())
        .expect_err("the clock moved back");
    assert_eq!(
        failed.reason(),
        "Clock: the clock cannot move back, from 2026-02-01T00:00:00.000Z to 2026-01-15T00:00:00.000Z"
    );
}

#[test]
#[story]
fn what_a_command_sets_off_failing_fails_its_step() {
    // No adapter of the fraud check: the policy a day's large outflow sets off dies calling it.
    let bank = InMemory::new(bank().unwrap());
    let account = Account::at("a-1");
    let history = [
        AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" },
        AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 },
    ];
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(&account, history.clone())
        .when(WithdrawMoney { account_id: "a-1", amount: 1500 })
        .replied(Balance { balance: 88_500 })
        .then(&account, [AccountEvent::MoneyWithdrawn { amount: 1500, balance_after: 88_500 }])
        .check_on(&bank);
    let failed = Story::new()
        .provide(CurrentActor::System("bank"))
        .given(&account, history)
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .replied(Balance { balance: 30_000 })
        .outcome_on(&bank)
        .expect_err("the policy died");
    assert_eq!(failed.step(), 3);
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy FraudReview ← DailyOutflowExceeded (DailyOutflow/a-1#1) died: FraudCheck.score is called, and the story neither stubs it nor has an adapter for it"
    );
}

#[test]
#[story]
fn what_a_command_sets_off_failing_kills_the_model_taken_a_command_at_a_time() {
    // As a driver a verification sends one command at a time, the model in
    // memory settles after each, and says what it set off that failed: a
    // settlement on an account not open is refunded, with no adapter of payments.
    let not = Verify::driver(&InMemory::new(bank().unwrap()))
        .provide(CurrentActor::Customer("sam"))
        .commands([
            act(open("a-1", "sam")),
            act(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 500 }),
        ])
        .walks(0, 0)
        .run()
        .expect_err("the policy died");
    assert_snapshot!(
        "what_a_command_sets_off_failing_kills_the_model_taken_a_command_at_a_time",
        not.message
    );
}

#[test]
#[story]
fn the_model_in_memory_starts_each_run_afresh() {
    let bank = model_bank();
    let story = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .replied(())
        .when(WithdrawMoney { account_id: "a-1", amount: 1 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 0, requested: 1 });
    story.check_on(&bank);
    story.check_on(&bank);
}

#[test]
#[story]
fn in_memory_a_story_of_what_a_client_sees_asserts_no_real_external_call() {
    let calls = Rc::new(Cell::new(0));
    let counted = calls.clone();
    let bank = InMemory::new(bank().unwrap()).adapter::<Score, _, _>(move |_| {
        counted.set(counted.get() + 1);
        async { Ok(Scored { risk: 0.0 }) }
    });
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 9_000 })
        .when(DepositMoney { account_id: "a-1", amount: 9_000 })
        .when(DepositMoney { account_id: "a-1", amount: 9_000 })
        .when(DepositMoney { account_id: "a-1", amount: 9_000 })
        .when(DepositMoney { account_id: "a-1", amount: 9_000 })
        .when(DepositMoney { account_id: "a-1", amount: 9_000 })
        .when(WithdrawMoney { account_id: "a-1", amount: 50_000 })
        .replied(Balance { balance: 4_000 })
        .check_on(&bank);
    assert_eq!(calls.get(), 1);
}

/// An invariant's probe asks each query with the values the run provided last, on either bank:
/// `AccountMovements` is asked as sam, so it never dies (an inline closure names no type). A
/// dynamic story's check provided nothing asks it without an actor, and it dies, as the system does;
/// so does a story's `holds_as_provided`, which asks as sam once the story provides sam.
#[test]
#[story]
fn a_dynamic_checks_probe_asks_with_what_the_run_provided() {
    fn asks_as_sam<D: Driver>(bank: &D) {
        Verify::driver(bank)
            .provide(CurrentActor::Customer("sam"))
            .commands([
                act(open("a-1", "sam")),
                act(DepositMoney { account_id: "a-1", amount: 10 }),
            ])
            .invariant("MovementsAreAsked", async |probe| {
                let a1 = ForAccount { account: "a-1" };
                let _ = probe.query_page(AccountMovements, a1, PageOptions::new()).await;
                Ok(())
            })
            .walks(0, 0)
            .check();
    }
    async fn movements_are_asked(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
        let a1 = ForAccount { account: "a-1" };
        probe.query_page(AccountMovements, a1, PageOptions::new()).await?;
        Ok(())
    }
    fn holds_as_sam<D: Driver>(bank: &D) {
        Story::new()
            .provide(CurrentActor::Customer("sam"))
            .when(open("a-1", "sam"))
            .holds_as_provided("MovementsAreAsked", movements_are_asked)
            .check_on(bank);
    }
    asks_as_sam(&crud_bank());
    asks_as_sam(&model_bank());
    let halted = DynStory::new()
        .holds("MovementsAreAsked", async |probe| {
            let a1 = ForAccount { account: "a-1" };
            probe.query_page(AccountMovements, a1, PageOptions::new()).await?;
            Ok(())
        })
        .outcome_on(&model_bank());
    let Err(Halt::Failed(failed)) = halted else {
        panic!("expected the check to fail, got {halted:?}");
    };
    let died = "Holds: MovementsAreAsked asked a query that died: AccountMovements needs the request context CurrentActor, and was asked without it";
    assert_eq!(failed.reason(), died);

    holds_as_sam(&crud_bank());
    holds_as_sam(&model_bank());
    let failed = Story::new()
        .holds_as_provided("MovementsAreAsked", movements_are_asked)
        .outcome_on(&model_bank())
        .expect_err("asked without an actor");
    assert_eq!(failed.reason(), died);
}
