//! A story fails on everything it does not account for, and says where.

mod calls;
mod definitions;
mod expectations;
mod reads;
mod reports;

use alchemy_domain_test::story::{Runs, StoryFailure};
use alchemy_domain_test::{InMemory, Story, story};
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank().unwrap()).stub::<Score>()
}

/// Sam's account, as Sam opened it.
#[story]
fn opened() -> AccountEvent {
    AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }
}

#[story]
fn withdraw(amount: u32) -> WithdrawMoney {
    WithdrawMoney { account_id: "a-1", amount: Cents::new(amount) }
}

fn failure<R>(story: &Story<R, impl Sized, impl Sized>) -> StoryFailure
where
    InMemory: Runs<R>,
{
    story.outcome_on(&in_memory()).expect_err("the story fails")
}
