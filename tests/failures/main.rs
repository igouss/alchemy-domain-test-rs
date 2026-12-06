//! A story fails on everything it does not account for, and says where.

mod definitions;
mod expectations;
mod reports;
mod unasserted;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::{Scenario, StoryFailure};
use bank_domain::*;

fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}

fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}

fn withdraw(amount: i64) -> WithdrawMoney {
    WithdrawMoney {
        account_id: "a-1".into(),
        amount: amount.into(),
    }
}

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("a time")
}

fn failure(scenario: Scenario<impl Sized>) -> StoryFailure {
    scenario.outcome().expect_err("the story fails")
}
