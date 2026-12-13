//! A story that enforces invariants fails at the command that would break
//! one, whoever sends it; one that does not runs as upstream's.

use super::{MoveMoney, Order, OrderEvent, PlaceOrder, Purse, PurseEvent, Spend, purses};
use alchemy_domain_test::story::{StoryFailure, WhiteBox};
use alchemy_domain_test::{Aggregate, InMemory, Story, story};

/// How the story fails on the purses, invariants enforced.
fn failure(story: &Story<WhiteBox, impl Sized, impl Sized>) -> StoryFailure {
    story.outcome_on(&InMemory::new(purses()).enforce_invariants()).expect_err("the story fails")
}

#[story]
fn overspending() -> Story<WhiteBox, impl Sized> {
    let purse = Purse::at("p-1");
    Story::new()
        .given(&purse, [PurseEvent::Filled { amount: 10 }])
        .when(Spend { purse: "p-1", amount: 30 })
        .then(&purse, [PurseEvent::Spent { amount: 30 }])
}

#[test]
fn without_the_option_a_command_may_break_an_invariant() {
    overspending()
        .state_is(&Purse::at("p-1"), |purse| purse.balance == -20)
        .check_on(&InMemory::new(purses()));
}

#[test]
fn with_the_option_the_command_that_would_break_one_fails_its_step() {
    let failed = failure(&overspending());
    assert_eq!(
        failed.reason(),
        "When: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
    );
    // Nothing of it committed: the story stops at it.
    assert_eq!(
        failed.to_string(),
        "When: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'\n\n  ✓ 1 Given      Purse/p-1: PurseEvent::Filled { amount: 10 }\n  ✗ 2 When       Spend { purse: \"p-1\", amount: 30 }\n    3 Then       Purse/p-1: PurseEvent::Spent { amount: 30 }\n  events so far\n    Purse/p-1: Filled"
    );
}

#[test]
#[story]
fn a_command_that_keeps_every_invariant_commits() {
    let purse = Purse::at("p-1");
    Story::new()
        .given(&purse, [PurseEvent::Filled { amount: 10 }])
        .when(Spend { purse: "p-1", amount: 10 })
        .then(&purse, [PurseEvent::Spent { amount: 10 }])
        .state_is(&purse, |purse| purse.balance == 0)
        .check_on(&InMemory::new(purses()).enforce_invariants());
}

#[test]
#[story]
fn history_a_story_is_given_is_not_held_to_the_invariants() {
    let purse = Purse::at("p-1");
    let model = InMemory::new(purses()).enforce_invariants();
    // An illegal state, built on purpose, and a command that mends it.
    Story::new()
        .given(&purse, [PurseEvent::Spent { amount: 5 }])
        .state_is(&purse, |purse| purse.balance == -5)
        .when(super::Fill { purse: "p-1", amount: 10 })
        .then(&purse, [PurseEvent::Filled { amount: 10 }])
        .state_is(&purse, |purse| purse.balance == 5)
        .check_on(&model);
    // A command that leaves it as illegal as it was is held to them.
    let failed = failure(
        &Story::new()
            .given(&purse, [PurseEvent::Spent { amount: 5 }])
            .when(super::Fill { purse: "p-1", amount: 1 }),
    );
    assert_eq!(
        failed.reason(),
        "When: Fill would leave Purse/p-1 breaking its invariant 'NeverNegative'"
    );
}

#[test]
#[story]
fn a_command_a_policy_sends_is_held_to_them() {
    let (order, purse) = (Order::at("o-1"), Purse::at("p-1"));
    let placing = || {
        Story::new()
            .given(&purse, [PurseEvent::Filled { amount: 10 }])
            .when(PlaceOrder { order: "o-1", purse: "p-1", price: 30 })
            .then(&order, [OrderEvent::OrderPlaced { purse: "p-1", price: 30 }])
    };
    placing().then(&purse, [PurseEvent::Spent { amount: 30 }]).check_on(&InMemory::new(purses()));
    let failed = failure(&placing().then_nothing(&purse));
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Billing ← OrderPlaced (Order/o-1#1) died: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'"
    );
}

#[test]
#[story]
fn a_decision_commits_on_no_instance_when_it_would_break_one() {
    let b = Purse::at("b");
    // `Purse/a` commits first, and keeps its invariant; `Purse/b` would not.
    let failed =
        failure(&Story::new().given(&b, [PurseEvent::Filled { amount: 10 }]).when(MoveMoney {
            from: "b",
            to: "a",
            amount: 30,
        }));
    assert_eq!(
        failed.reason(),
        "When: MoveMoney would leave Purse/b breaking its invariant 'NeverNegative'"
    );
    // Neither instance has anything of it.
    assert_eq!(
        failed.to_string(),
        "When: MoveMoney would leave Purse/b breaking its invariant 'NeverNegative'\n\n  ✓ 1 Given      Purse/b: PurseEvent::Filled { amount: 10 }\n  ✗ 2 When       MoveMoney { from: \"b\", to: \"a\", amount: 30 }\n  events so far\n    Purse/b: Filled\n    Purse/a: nothing"
    );
}

#[test]
#[story]
fn a_command_that_records_nothing_on_an_illegal_instance_commits() {
    let (illegal, other) = (Purse::at("p-1"), Purse::at("p-2"));
    Story::new()
        .given(&illegal, [PurseEvent::Spent { amount: 5 }])
        .when(super::Fill { purse: "p-2", amount: 10 })
        .then(&other, [PurseEvent::Filled { amount: 10 }])
        .state_is(&illegal, |purse| purse.balance == -5)
        .check_on(&InMemory::new(purses()).enforce_invariants());
}
