//! A story fails on everything it does not account for, and says where.

mod calls;
mod definitions;
mod expectations;
mod reports;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::{Runs, StoryFailure};
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank()).stub::<Score>()
}

/// Sam's account, as Sam opened it.
#[story]
fn opened() -> AccountEvent {
    AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }
}

#[story]
fn withdraw(amount: i64) -> WithdrawMoney {
    WithdrawMoney { account_id: "a-1", amount: amount.into() }
}

fn failure<R>(story: &Story<R, impl Sized>) -> StoryFailure
where
    InMemory: Runs<R>,
{
    story.outcome_on(&in_memory()).expect_err("the story fails")
}
