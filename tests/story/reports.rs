//! How a failed story reads: every step with its mark, what the failing one
//! expected and got, and the events so far.

use super::*;
use alchemy_domain_test::story::{StepStatus, StoryFailure};

/// Each stream of a failure's events so far, with the names of its events.
fn events_so_far(failed: &StoryFailure) -> Vec<(String, Vec<String>)> {
    (failed.events().iter()).map(|(stream, events)| (stream.to_string(), events.clone())).collect()
}

/// Upstream: Story.test.ts "a failed then reports every step and the events so far"
#[test]
#[story]
fn a_failed_then_reports_every_step_and_the_events_so_far() {
    let c1 = Counter::at("c-1");
    let failed = Story::new()
        .clock("2026-03-01T09:00:00Z")
        .given(&c1, [CounterEvent::Incremented { by: 2, total: 2 }])
        .when(Increment { id: "c-1", by: 3 })
        .then(&c1, [CounterEvent::Incremented { by: 4, total: 6 }])
        .replied(Total { total: 6 })
        .outcome_on(&counters())
        .expect_err("it was incremented by 3");
    assert_eq!(failed.step(), 4);
    assert_eq!(
        failed.reason(),
        "Then: on Counter/c-1\n  expected [Incremented { by: 4, total: 6 }]\n  actual   [Incremented { by: 3, total: 5 }]"
    );
    assert_eq!(
        failed.to_string(),
        [
            failed.reason().as_str(),
            "",
            "  ✓ 1 Clock      2026-03-01T09:00:00.000Z",
            "  ✓ 2 Given      Counter/c-1: Incremented { by: 2, total: 2 }",
            "  ✓ 3 When       Increment { id: \"c-1\", by: 3 }",
            "  ✗ 4 Then       Counter/c-1: expected Incremented { by: 4, total: 6 }",
            "                              got      Incremented { by: 3, total: 5 }",
            "    5 Replied    Total { total: 6 }",
            "  events so far",
            "    Counter/c-1: Incremented → Incremented",
        ]
        .join("\n")
    );
    assert_eq!(
        failed.steps().iter().map(|step| step.status).collect::<Vec<_>>(),
        [
            StepStatus::Passed,
            StepStatus::Passed,
            StepStatus::Passed,
            StepStatus::Failed,
            StepStatus::NotRun
        ]
    );
    assert_eq!(
        events_so_far(&failed),
        [("Counter/c-1".to_string(), vec!["Incremented".to_string(), "Incremented".to_string()])]
    );
}

/// Upstream: Story.test.ts "an unasserted rejection is marked on its command"
#[test]
#[story]
fn an_unasserted_rejection_is_marked_on_its_command() {
    let c1 = Counter::at("c-1");
    let failed = Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 2, total: 2 }])
        .when(Increment { id: "c-1", by: 99 })
        .then_nothing(&c1)
        .outcome_on(&counters())
        .expect_err("TooBig is not asserted");
    assert_eq!(failed.step(), 2);
    assert_eq!(failed.steps()[2].status, StepStatus::NotRun);
    assert_eq!(
        failed.to_string(),
        [
            "the command was rejected with TooBig, which no step asserts",
            "",
            "  ✓ 1 Given      Counter/c-1: Incremented { by: 2, total: 2 }",
            "  ✗ 2 When       Increment { id: \"c-1\", by: 99 }",
            "                 rejected TooBig { max: 10 }",
            "    3 Then       Counter/c-1: nothing new",
            "  events so far",
            "    Counter/c-1: Incremented",
        ]
        .join("\n")
    );
}

/// Upstream: Story.test.ts "a wrong rejection shows what was expected and what came"
#[test]
#[story]
fn a_wrong_rejection_shows_what_was_expected_and_what_came() {
    let failed = Story::new()
        .when(Increment { id: "c-1", by: 99 })
        .rejected(TooBig { max: 5 })
        .outcome_on(&counters())
        .expect_err("the max is 10");
    assert_eq!(failed.reason(), "Rejected: expected TooBig { max: 5 }, got TooBig { max: 10 }");
    assert_eq!(
        failed.to_string().split("\n\n").nth(1),
        Some(
            [
                "  ✓ 1 When       Increment { id: \"c-1\", by: 99 }",
                "  ✗ 2 Rejected   expected TooBig { max: 5 }",
                "                 got      TooBig { max: 10 }",
                "  events so far",
                "    Counter/c-1: nothing",
            ]
            .join("\n")
            .as_str()
        )
    );
}

/// Calls the approval whenever a counter is capped.
struct Boom;

impl Policy for Boom {
    const NAME: &'static str = "Boom";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Counter>();
    }
}

impl Reacts<Counter> for Boom {
    fn reacts_to(event: &CounterEvent) -> bool {
        *event == CounterEvent::Capped
    }
    async fn react(&self, cx: Effects, _: Trigger<Counter>) {
        let _ = cx.call(Check { total: 0 }).await;
    }
}

/// Upstream: Story.test.ts "a failed policy is marked on the step that ran it"
#[test]
#[story]
fn a_failed_policy_is_marked_on_the_step_that_ran_it() {
    let breaks = InMemory::new(
        Model::builder("Breaks").aggregate(Counter).policy(|_| Boom).build().expect("a model"),
    )
    .adapter_exit(|_: Check| async { Exit::Die("boom") });
    let failed = Story::new()
        .when(Increment { id: "c-1", by: 1 })
        .when(Cap { id: "c-1" })
        .then(
            &Counter::at("c-1"),
            [CounterEvent::Incremented { by: 1, total: 1 }, CounterEvent::Capped],
        )
        .outcome_on(&breaks)
        .expect_err("Boom died");
    assert_eq!(failed.step(), 2);
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Boom ← Capped (Counter/c-1#2) died: boom"
    );
    assert_eq!(
        failed.to_string().split("\n\n").last(),
        Some(
            [
                "  ✓ 1 When       Increment { id: \"c-1\", by: 1 }",
                "  ✗ 2 When       Cap { id: \"c-1\" }",
                "    3 Then       Counter/c-1: Incremented { by: 1, total: 1 }, Capped",
                "  events so far",
                "    Counter/c-1: Incremented → Capped",
            ]
            .join("\n")
            .as_str()
        )
    );
}

/// Upstream: Story.test.ts "fails on a committed event no step asserts"
#[test]
#[story]
fn fails_on_a_committed_event_no_step_asserts() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 2, total: 2 }])
        .when(Increment { id: "c-1", by: 3 })
        .replied(Total { total: 5 })
        .outcome_on(&counters())
        .expect_err("Incremented is not asserted");
    assert_eq!(failed.step(), 3);
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Counter/c-1: Incremented { by: 3, total: 5 } (from step 2)"
    );
    assert_eq!(
        failed.to_string().split("\n\n").nth(1),
        Some(
            [
                "  ✓ 1 Given      Counter/c-1: Incremented { by: 2, total: 2 }",
                "  ✓ 2 When       Increment { id: \"c-1\", by: 3 }",
                "  ✓ 3 Replied    Total { total: 5 }",
                "  ✗   end        Counter/c-1: Incremented { by: 3, total: 5 } (from step 2)",
                "  events so far",
                "    Counter/c-1: Incremented → Incremented",
            ]
            .join("\n")
            .as_str()
        )
    );
}

/// Upstream: Story.test.ts "fails on the events after the ones a then names"
#[test]
#[story]
fn fails_on_the_events_after_the_ones_a_then_names() {
    let failed = Story::new()
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 10, total: 10 }])
        .when(Increment { id: "c-1", by: 6 })
        .call(|check: &Check| check.total == 16)
        .succeed::<Check>(Approved { ok: true })
        .then(&Counter::at("c-1"), [CounterEvent::Incremented { by: 6, total: 16 }])
        .outcome_on(&counters())
        .expect_err("Capped is not asserted");
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Counter/c-1: Capped (from step 4)"
    );
}

/// Upstream: Story.test.ts "fails on events a policy commits on a stream no step names"
#[test]
#[story]
fn fails_on_events_a_policy_commits_on_a_stream_no_step_names() {
    let failed = Story::new()
        .when(MakeMove { id: "m-1", from: "c-1", to: "c-2", amount: 30 })
        .then(&Move::at("m-1"), [MoveEvent::Moved { from: "c-1", to: "c-2", amount: 30 }])
        .outcome_on(&counters())
        .expect_err("Capped is not asserted");
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Counter/c-1: Capped (from step 1)"
    );
    assert_eq!(
        events_so_far(&failed),
        [
            ("Move/m-1".to_string(), vec!["Moved".to_string()]),
            ("Counter/c-1".to_string(), vec!["Capped".to_string()]),
        ]
    );
}
