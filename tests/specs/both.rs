//! One story, two banks: a CRUD service over tables, and the event-sourced
//! model in memory. Each story says only what a client does and sees, so
//! both hold it.

use super::{crud_bank, model_bank, open};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use bank_domain::*;

#[story]
fn row(seq: u32, amount: i64) -> LedgerRow {
    LedgerRow {
        id: format!("Account/a-1:{seq}"),
        account: "a-1",
        kind: MovementKind::Deposit,
        amount: amount.into(),
    }
}

#[story]
fn deposits_add_up_to_the_balance() -> Story {
    Story::new()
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
fn only_the_owner_withdraws_and_never_beyond_the_balance() -> Story {
    Story::new()
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 2000 })
        .provide(CurrentActor::Customer("sam"))
        .when(WithdrawMoney { account_id: "a-1", amount: 1500 })
        .replied(Balance { balance: 500 })
        .when(WithdrawMoney { account_id: "a-1", amount: 600 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: 500, requested: 600 })
        .provide(CurrentActor::Customer("kim"))
        .when(WithdrawMoney { account_id: "a-1", amount: 1 })
        .rejected(WithdrawRejection::NotOwner)
}

#[story]
fn the_owner_pages_through_the_movements() -> Story {
    Story::new()
        .when(open("a-1", "sam"))
        .when(DepositMoney { account_id: "a-1", amount: 10 })
        .when(DepositMoney { account_id: "a-1", amount: 20 })
        .when(DepositMoney { account_id: "a-1", amount: 30 })
        .provide(CurrentActor::Customer("sam"))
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
    // No adapter of the fraud check: the policy a large withdrawal sets off dies calling it.
    let bank = InMemory::new(bank());
    Story::new()
        .when(DepositMoney { account_id: "a-1", amount: 2000 })
        .replied(Balance { balance: 2000 })
        .check_on(&bank);
    let failed = Story::new()
        .when(DepositMoney { account_id: "a-1", amount: 2000 })
        .when(WithdrawMoney { account_id: "a-1", amount: 1500 })
        .replied(Balance { balance: 500 })
        .outcome_on(&bank)
        .expect_err("the policy died");
    assert_eq!(failed.step(), 2);
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy FraudScreening ← MoneyWithdrawn (Account/a-1#2) died: FraudCheck.score is called, and the story neither stubs it nor has an adapter for it"
    );
}

#[test]
#[story]
fn what_a_command_sets_off_failing_kills_the_model_taken_a_command_at_a_time() {
    // As a driver a verification sends one command at a time, the model in
    // memory settles after each, and says what it set off that failed.
    let not = Verify::driver(&InMemory::new(bank()))
        .commands([
            act(DepositMoney { account_id: "a-1", amount: 2000 }),
            act(WithdrawMoney { account_id: "a-1", amount: 1500 }),
        ])
        .walks(0, 0)
        .run()
        .expect_err("the policy died");
    assert_eq!(
        not.message,
        [
            "the system never dies is broken: WithdrawMoney { account_id: \"a-1\", amount: 1500 } died: what it set off failed: policy FraudScreening ← MoneyWithdrawn (Account/a-1#2) died: FraudCheck.score is called, and the host has no adapter for it",
            "  The shortest sequence found that breaks it (2 commands: every shorter sequence was run), as a story:",
            "    Story::new()",
            "        .when(DepositMoney { account_id: \"a-1\", amount: 2000 })",
            "        .replied(Balance { balance: 2000 })",
            "        .when(WithdrawMoney { account_id: \"a-1\", amount: 1500 })",
            "",
            "  ✗ the system never dies: broken, looked at 10 times",
            "  6 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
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
