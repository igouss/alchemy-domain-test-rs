//! A policy suspends on a call to a stubbed external system until a step
//! answers it: with a success, the operation's declared error or a defect,
//! by tag when several wait. A call no step checks fails the story.

use super::*;

/// Upstream: Story.test.ts "suspends a policy on an external system call until it is answered"
#[test]
#[story]
fn suspends_a_policy_on_an_external_system_call_until_it_is_answered() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call(|check: &Check| check.total == 16)
        .then(&c1, [CounterEvent::Incremented { by: 6, total: 16 }])
        .succeed::<Check>(Approved { ok: true })
        .then(&c1, [CounterEvent::Capped])
        .state_is(&c1, |counter| counter.capped)
        .check_on(&counters());
}

/// Upstream: Story.test.ts "answers two pending calls by tag, in any order"
#[test]
#[story]
fn answers_two_pending_calls_by_tag_in_any_order() {
    let (c1, c2) = (Counter::at("c-1"), Counter::at("c-2"));
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .given(&c2, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .when(Increment { id: "c-2", by: 10 })
        .call_as("c1", |check: &Check| check.total == 16)
        .call_as("c2", |check: &Check| check.total == 20)
        .succeed_as::<Check>("c2", Approved { ok: false })
        .succeed_as::<Check>("c1", Approved { ok: true })
        .then(&c1, [CounterEvent::Incremented { by: 6, total: 16 }, CounterEvent::Capped])
        .then(&c2, [CounterEvent::Incremented { by: 10, total: 20 }])
        .check_on(&counters());
}

/// Upstream: Story.test.ts "tags identical calls in the order they were made"
#[test]
#[story]
fn tags_identical_calls_in_the_order_they_were_made() {
    let (c1, c2) = (Counter::at("c-1"), Counter::at("c-2"));
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .given(&c2, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .when(Increment { id: "c-2", by: 6 })
        .call_as("c1", |check: &Check| check.total == 16)
        .call_as("c2", |check: &Check| check.total == 16)
        .succeed_as::<Check>("c1", Approved { ok: false })
        .succeed_as::<Check>("c2", Approved { ok: true })
        .then(&c1, [CounterEvent::Incremented { by: 6, total: 16 }])
        .then(&c2, [CounterEvent::Incremented { by: 6, total: 16 }, CounterEvent::Capped])
        .check_on(&counters());
}

/// Upstream: Story.test.ts "fails a pending call with the operation's declared error"
#[test]
#[story]
fn fails_a_pending_call_with_the_operations_declared_error() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call(|check: &Check| check.total == 16)
        .fail::<Check>(ApprovalUnavailable)
        .then(&c1, [CounterEvent::Incremented { by: 6, total: 16 }])
        .state_is(&c1, |counter| !counter.capped)
        .check_on(&counters());
}

/// Upstream: Story.test.ts "a pending call that dies fails the policy"
#[test]
#[story]
fn a_pending_call_that_dies_fails_the_policy() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call_as("c1", |check: &Check| check.total == 16)
        .die_as::<Check>("c1", "socket closed")
        .outcome_on(&counters())
        .expect_err("the policy died");
    assert_eq!(failed.step(), 4);
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy CapWhenLarge ← Incremented (Counter/c-1#2) died: socket closed"
    );
}

/// Upstream: Story.test.ts "answering a call no call step checked fails"
#[test]
#[story]
fn answering_a_call_no_call_step_checked_fails() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .succeed::<Check>(Approved { ok: true })
        .outcome_on(&counters())
        .expect_err("no call step checked it");
    assert_eq!(
        failed.reason(),
        "Answer: Approval.check(Check { total: 16 }) is answered before a call step checks its arguments"
    );
}

/// Upstream: Story.test.ts "an untagged succeed with several pending calls fails"
#[test]
#[story]
fn an_untagged_succeed_with_several_pending_calls_fails() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .given(&Counter::at("c-2"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .when(Increment { id: "c-2", by: 6 })
        .succeed::<Check>(Approved { ok: true })
        .outcome_on(&counters())
        .expect_err("two calls wait");
    assert_eq!(
        failed.reason(),
        "Answer: 2 pending calls to Approval.check; name each with call_as(\"<tag>\", ...) and answer it by tag"
    );
}

/// Upstream: Story.test.ts "answering a tag no call has fails"
#[test]
#[story]
fn answering_a_tag_no_call_has_fails() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call_as("c1", |check: &Check| check.total == 16)
        .succeed_as::<Check>("c3", Approved { ok: true })
        .outcome_on(&counters())
        .expect_err("no call is c3");
    assert_eq!(failed.reason(), "Answer: no pending call is named \"c3\"; named: \"c1\"");
}

/// Upstream: Story.test.ts "fails on an unanswered external system call"
#[test]
#[story]
fn fails_on_an_unanswered_external_system_call() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 9 })
        .outcome_on(&counters())
        .expect_err("the check is not answered");
    assert_eq!(
        failed.reason(),
        "unanswered external system calls at the end of the story: [Approval.check(Check { total: 19 })]"
    );
}
