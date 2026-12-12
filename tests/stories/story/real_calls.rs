//! A real call to an external system, through an adapter (upstream's Story.test.ts): a step
//! checks what it was sent, then asserts what it returned, its declared error, or its death.

use super::*;
use crate::later::later;
use std::cell::Cell;
use std::rc::Rc;
use std::thread;

/// The counters, with the approval called for real: 20 and over is
/// unavailable, 17 breaks the connection, 19 answers slowly, and even totals
/// are approved.
#[story]
fn real() -> InMemory {
    InMemory::new(model()).adapter_exit(|Check { total }| async move {
        match total {
            20.. => Exit::Failure(ApprovalUnavailable),
            17 => Exit::Die("socket closed"),
            19 => Exit::Success(later(Approved { ok: false }).await),
            _ => Exit::Success(Approved { ok: total % 2 == 0 }),
        }
    })
}

/// Upstream: Story.test.ts "asserts what a real call was sent and returned"
#[test]
#[story]
fn asserts_what_a_real_call_was_sent_and_returned() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call(|check: &Check| check.total == 16)
        .returned::<Check>(Approved { ok: true })
        .then(&c1, [CounterEvent::Incremented { by: 6, total: 16 }, CounterEvent::Capped])
        .check_on(&real());
}

/// Upstream: Story.test.ts "asserts a real call's declared error"
#[test]
#[story]
fn asserts_a_real_calls_declared_error() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 10 })
        .call(|check: &Check| check.total == 20)
        .failed::<Check>(ApprovalUnavailable)
        .then(&c1, [CounterEvent::Incremented { by: 10, total: 20 }])
        .check_on(&real());
}

/// Upstream: Story.test.ts "asserts that a real call died"
#[test]
#[story]
fn asserts_that_a_real_call_died() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 7 })
        .call_as("c1", |check: &Check| check.total == 17)
        .died_as::<Check>("c1")
        .outcome_on(&real())
        .expect_err("the policy did not handle the defect");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy CapWhenLarge ← Incremented (Counter/c-1#2) died: socket closed"
    );
}

/// Upstream: Story.test.ts "waits for a slow real call"
#[test]
#[story]
fn waits_for_a_slow_real_call() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 9 })
        .call(|check: &Check| check.total == 19)
        .returned::<Check>(Approved { ok: false })
        .then(&c1, [CounterEvent::Incremented { by: 9, total: 19 }])
        .check_on(&real());
}

/// Upstream: Story.test.ts "a real call returning something else fails"
#[test]
#[story]
fn a_real_call_returning_something_else_fails() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call(|check: &Check| check.total == 16)
        .returned::<Check>(Approved { ok: false })
        .outcome_on(&real())
        .expect_err("it was approved");
    assert_eq!(
        failed.reason(),
        "Returned: Approval.check(Check { total: 16 })\n  expected Ok(Approved { ok: false })\n  actual   Ok(Approved { ok: true })"
    );
}

/// Upstream: Story.test.ts "a real call no step asserts fails the story"
#[test]
#[story]
fn a_real_call_no_step_asserts_fails_the_story() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call(|check: &Check| check.total == 16)
        .outcome_on(&real())
        .expect_err("no step asserts how it ended");
    assert_eq!(
        failed.reason(),
        "real external system calls no step asserts (use returned, failed or died): [Approval.check(Check { total: 16 })]"
    );
}

/// Upstream: Story.test.ts "asserting a real call no call step checked fails"
#[test]
#[story]
fn asserting_a_real_call_no_call_step_checked_fails() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .returned::<Check>(Approved { ok: true })
        .outcome_on(&real())
        .expect_err("no call step checked it");
    assert_eq!(
        failed.reason(),
        "Returned: Approval.check(Check { total: 16 }) is asserted before a call step checks its arguments"
    );
}

#[test]
#[story]
fn a_real_call_answered_from_another_thread_runs_on_the_thread_that_checks_the_story() {
    let resumed_on = Rc::new(Cell::new(None));
    let seen = resumed_on.clone();
    let driver = InMemory::new(model()).adapter_exit(move |Check { total }| {
        let seen = seen.clone();
        async move {
            let approved = later(Approved { ok: total % 2 == 0 }).await;
            seen.set(Some(thread::current().id()));
            Exit::Success(approved)
        }
    });
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 9 })
        .call(|check: &Check| check.total == 19)
        .returned::<Check>(Approved { ok: false })
        .then(&c1, [CounterEvent::Incremented { by: 9, total: 19 }])
        .check_on(&driver);
    assert_eq!(resumed_on.get(), Some(thread::current().id()));
}
