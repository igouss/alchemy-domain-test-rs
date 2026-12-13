//! What a query's handler reads through `Ask`: the views and streams of the model as it
//! stands, written by the command just before, and the story's clock; and a read of a view the
//! model does not hold, which kills the query.

use crate::opened::opened_by;
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::{
    Aggregate, Exit, InMemory, Int, Message, Model, Story, Timestamp, story,
};
use bank_domain::*;
use std::convert::Infallible;

/// An account at a glance: its balance as its holder's view folded it, how many balance
/// cards its stream holds, and when it was asked.
#[derive(Clone, Debug, PartialEq, Message)]
struct Glance {
    balance: Option<Int>,
    cards: usize,
    asked: Timestamp,
}

/// One account at a glance, read from the model as it stands: a query that holds nothing.
#[derive(Query)]
#[query(input = ForAccount, output = Glance)]
struct AccountGlance;

impl Answers<AccountGlance> for AccountGlance {
    fn answer(&self, input: &ForAccount, ask: &Ask<'_>) -> Exit<Glance, Infallible> {
        let (world, account) = (ask.world(), input.account.as_str());
        Exit::Success(Glance {
            balance: world.view(AccountHolder, account).map(|holder| holder.balance),
            cards: world.entries(BalanceCard, account).len(),
            asked: ask.now(),
        })
    }
}

#[test]
#[story]
fn a_query_reads_the_view_and_stream_a_command_just_wrote_and_the_story_clock() {
    let model = Model::builder("Glances")
        .aggregate(Account)
        .view(AccountHolder)
        .projection(|_| BalanceCards)
        .stream(BalanceCard)
        .query(AccountGlance, |_| AccountGlance)
        .build()
        .unwrap();
    let sam = Account::at("sam-1");
    Story::new()
        .clock("2026-03-01T09:00:00Z")
        .given(&sam, [opened_by("sam")])
        .provide(CurrentActor::Customer("sam"))
        .when(DepositMoney { account_id: "sam-1", amount: 10 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }])
        .query(
            AccountGlance,
            ForAccount { account: "sam-1" },
            Glance { balance: Some(10), cards: 1, asked: "2026-03-01T09:00:00Z" },
        )
        .check_on(&InMemory::new(model));
}

/// A model that answers `AccountGlance` but holds neither `AccountHolder` nor `BalanceCard`.
#[test]
#[story]
fn a_query_whose_handler_reads_a_view_the_model_does_not_hold_dies_of_it() {
    let model = Model::builder("Blind")
        .aggregate(Account)
        .query(AccountGlance, |_| AccountGlance)
        .build()
        .unwrap();
    let failure = Story::new()
        .given(&Account::at("sam-1"), [opened_by("sam")])
        .query(
            AccountGlance,
            ForAccount { account: "sam-1" },
            Glance { balance: None, cards: 0, asked: "1970-01-01T00:00:00Z" },
        )
        .outcome_on(&InMemory::new(model))
        .expect_err("the handler reads AccountHolder");
    assert_eq!(
        failure.reason(),
        "Query: AccountGlance died: the model Blind has no view AccountHolder"
    );
}
