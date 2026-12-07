//! The steps of a story: given, when, then, replied, rejected, state, view
//! and emitted, over the counters and the moves between them.

use super::*;
use alchemy_domain_test::message::Matches;

/// Upstream: Story.test.ts "decides, evolves, replies and projects"
#[test]
#[story]
fn decides_evolves_replies_and_projects() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 2, total: 2 }])
        .when(Increment { id: "c-1", by: 3 })
        .then(&c1, [CounterEvent::Incremented { by: 3, total: 5 }])
        .replied(Total { total: 5 })
        .view(Totals, "c-1", Total { total: 5 })
        .emitted(History, "c-1", [Logged { by: 2 }, Logged { by: 3 }])
        .check_on(&counters());
}

/// A pattern for part of a counter's state: its total, whatever else.
#[derive(Debug)]
struct WithTotal(i64);

impl Matches<CounterState> for WithTotal {
    fn matches(&self, actual: &CounterState) -> bool {
        actual.total == self.0
    }
}

/// Upstream: Story.test.ts "asserts part of an aggregate's state"
#[test]
#[story]
fn asserts_part_of_an_aggregates_state() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 2, total: 2 }])
        .state(&c1, WithTotal(2))
        .state(&c1, CounterState { total: 2, capped: false })
        .check_on(&counters());
}

/// Upstream: Story.test.ts "a partial state that does not match fails"
#[test]
#[story]
fn a_partial_state_that_does_not_match_fails() {
    let c1 = Counter::at("c-1");
    let failed = Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 2, total: 2 }])
        .state(&c1, WithTotal(3))
        .outcome_on(&counters())
        .expect_err("the total is 2");
    assert_eq!(
        failed.reason(),
        "State: Counter/c-1\n  expected WithTotal(3)\n  actual   CounterState { total: 2, capped: false }"
    );
}

/// Upstream: Story.test.ts "asserts rejections"
#[test]
#[story]
fn asserts_rejections() {
    Story::new()
        .when(Increment { id: "c-1", by: 11 })
        .rejected(TooBig { max: 10 })
        .then_nothing(&Counter::at("c-1"))
        .check_on(&counters());
}

/// Upstream: Story.test.ts "fails on an unasserted rejection"
#[test]
#[story]
fn fails_on_an_unasserted_rejection() {
    let failed = Story::new()
        .when(Increment { id: "c-1", by: 99 })
        .outcome_on(&counters())
        .expect_err("TooBig is not asserted");
    assert_eq!(failed.reason(), "the command was rejected with TooBig, which no step asserts");
}

/// Upstream: Story.test.ts "routes one event to two keys, each with its own handlers"
#[test]
#[story]
fn routes_one_event_to_two_keys_each_with_its_own_handlers() {
    let (c1, c2, m1) = (Counter::at("c-1"), Counter::at("c-2"), Move::at("m-1"));
    Story::new()
        .when(MakeMove { id: "m-1", from: "c-1", to: "c-2", amount: 30 })
        .then(&m1, [MoveEvent::Moved { from: "c-1", to: "c-2", amount: 30 }])
        .view(Flows, "c-1", Balance { balance: -30 })
        .view(Flows, "c-2", Balance { balance: 30 })
        .emitted(Flows, "c-1", [Flowed { direction: "out", amount: 30 }])
        .emitted_is(Flows, "c-2", |entries| {
            entries.iter().map(|e| e.event.direction.as_str()).eq(["in"])
                && entries[0].state == Balance { balance: 30 }
        })
        // A policy listening to a view receives the view's state.
        .then(&c1, [CounterEvent::Capped])
        .then_nothing(&c2)
        .check_on(&counters());
}

/// Upstream: Story.test.ts "a view consumes another view's events with its state"
#[test]
#[story]
fn a_view_consumes_another_views_events_with_its_state() {
    Story::new()
        .given(&Move::at("m-1"), [MoveEvent::Moved { from: "c-1", to: "c-2", amount: 120 }])
        .view(Rich, "c-2", Standing { rich: true })
        .view(Rich, "c-1", Standing { rich: false })
        .check_on(&counters());
}

/// Upstream: Story.test.ts "history reaches views but never policies"
#[test]
#[story]
fn history_reaches_views_but_never_policies() {
    Story::new()
        .given(&Move::at("m-1"), [MoveEvent::Moved { from: "c-1", to: "c-2", amount: 30 }])
        .view(Flows, "c-1", Balance { balance: -30 })
        .then_nothing(&Counter::at("c-1"))
        .check_on(&counters());
}
