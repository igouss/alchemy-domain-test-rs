//! One spec, two banks: a CRUD service over tables, and the event-sourced
//! model run by a host. Each spec says only what a client observes, so
//! both hold it.

use super::{at, balance, crud_bank, customer, deposit, model_bank, of, open, withdraw};
use alchemy_domain_test::host::Host;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use bank_domain::*;

fn row(seq: u32, amount: i64) -> LedgerRow {
    LedgerRow {
        id: format!("Account/a-1:{seq}"),
        account: "a-1".into(),
        kind: MovementKind::Deposit,
        amount: amount.into(),
    }
}

fn deposits_add_up_to_the_balance() -> Spec {
    Spec::new()
        .setup(open("a-1", "sam"))
        .when(deposit("a-1", 100))
        .replied(balance(100))
        .when(deposit("a-1", 50))
        .replied(balance(150))
        .when(deposit("a-1", 20_000))
        .rejected(DepositRejection::TooLarge { max: 10_000.into() })
        .query::<AccountTotal>(
            of("a-1"),
            Total {
                total: 150.into(),
                movements: 2,
            },
        )
}

fn only_the_owner_withdraws_and_never_beyond_the_balance() -> Spec {
    Spec::new()
        .setup(open("a-1", "sam"))
        .setup(deposit("a-1", 2000))
        .provide(customer("sam"))
        .when(withdraw("a-1", 1500))
        .replied(balance(500))
        .when(withdraw("a-1", 600))
        .rejected(WithdrawRejection::InsufficientFunds {
            balance: 500.into(),
            requested: 600.into(),
        })
        .provide(customer("kim"))
        .when(withdraw("a-1", 1))
        .rejected(WithdrawRejection::NotOwner)
}

fn the_owner_pages_through_the_movements() -> Spec {
    Spec::new()
        .setup(open("a-1", "sam"))
        .setup(deposit("a-1", 10))
        .setup(deposit("a-1", 20))
        .setup(deposit("a-1", 30))
        .provide(customer("sam"))
        // Two a page by default.
        .query_rows::<AccountMovements>(of("a-1"), PageOptions::new(), [row(2, 10), row(3, 20)])
        .query_page::<AccountMovements>(
            of("a-1"),
            PageOptions::new().after("Account/a-1:3"),
            Page {
                entries: vec![row(4, 30)],
                cursor: None,
            },
        )
        // Three at most.
        .query_page_is::<AccountMovements>(of("a-1"), PageOptions::new().take(10), |page| {
            (page.entries.len() == 3)
                .then_some(())
                .ok_or_else(|| format!("{} rows", page.entries.len()))
        })
        .provide(customer("kim"))
        .query_rejected::<AccountMovements>(of("a-1"))
        .rejected(NotYourAccount {
            account: "a-1".into(),
        })
}

#[test]
fn the_crud_bank_holds_every_spec() {
    let bank = crud_bank();
    deposits_add_up_to_the_balance().check_on(&bank);
    only_the_owner_withdraws_and_never_beyond_the_balance().check_on(&bank);
    the_owner_pages_through_the_movements().check_on(&bank);
}

#[test]
fn the_event_sourced_bank_holds_the_same_specs() {
    let bank = model_bank();
    deposits_add_up_to_the_balance().check_on(&bank);
    only_the_owner_withdraws_and_never_beyond_the_balance().check_on(&bank);
    the_owner_pages_through_the_movements().check_on(&bank);
}

#[test]
fn a_host_driver_moves_the_model_clock_only_forward() {
    Spec::new()
        .clock(at("2026-02-01"))
        .advance(std::time::Duration::from_secs(60))
        .when(deposit("a-1", 1))
        .replied(balance(1))
        .check_on(&model_bank());
    let failed = Spec::new()
        .clock(at("2026-02-01"))
        .clock(at("2026-01-15"))
        .outcome_on(&model_bank())
        .expect_err("the clock moved back");
    assert_eq!(
        failed.reason(),
        "Clock: the clock cannot move back, from 2026-02-01T00:00:00.000Z to 2026-01-15T00:00:00.000Z"
    );
}

#[test]
fn what_a_command_sets_off_failing_fails_its_step() {
    // No adapter of the fraud check: the policy a large withdrawal sets off dies calling it.
    let bank = HostDriver::new(bank());
    Spec::new()
        .when(deposit("a-1", 2000))
        .replied(balance(2000))
        .check_on(&bank);
    let failed = Spec::new()
        .setup(deposit("a-1", 2000))
        .when(withdraw("a-1", 1500))
        .replied(balance(500))
        .outcome_on(&bank)
        .expect_err("the policy died");
    assert_eq!(failed.step(), 2);
    assert_eq!(
        failed.reason(),
        "When: WithdrawMoney died: what it set off failed: policy FraudScreening ← MoneyWithdrawn (Account/a-1#2) died: FraudCheck.score is called, and the host has no adapter for it"
    );
}

#[test]
fn a_host_driver_starts_each_run_on_a_fresh_host() {
    let bank = HostDriver::with(|| {
        Host::builder(bank())
            .provide(customer("sam"))
            .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
    });
    let spec = Spec::new()
        .when(open("a-1", "sam"))
        .replied(())
        .when(withdraw("a-1", 1))
        .rejected(WithdrawRejection::InsufficientFunds {
            balance: 0.into(),
            requested: 1.into(),
        });
    spec.check_on(&bank);
    spec.check_on(&bank);
}
