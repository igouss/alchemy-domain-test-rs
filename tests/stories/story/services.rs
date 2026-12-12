//! What a command's middleware would provide, a story provides: one value
//! for every command after it, or one computed for each command.

use super::*;
use alchemy_domain_test::dynamic::StreamRef;
use std::cell::Cell;

/// Upstream: Story.test.ts "decide reads the context its command's middleware provides"
#[test]
#[story]
fn decide_reads_the_context_its_commands_middleware_provides() {
    let c1 = Counter::at("c-1");
    Story::new()
        .given(&c1, [CounterEvent::Incremented { by: 4, total: 4 }])
        .provide(Operator("sam"))
        .when(ResetCounter { id: "c-1" })
        .then(&c1, [CounterEvent::WasReset { by: "sam" }])
        .replied(Total { total: 0 })
        .provide(Operator("guest"))
        .when(ResetCounter { id: "c-1" })
        .rejected(NotAnOperator)
        .check_on(&counters());
}

/// Upstream: test/types/Story.ts "Reset needs Story.provide(Test/Operator) before it", a type
/// error there: sent without the context it declares, a command dies, naming it.
#[test]
#[story]
fn a_command_sent_without_its_context_dies_naming_it() {
    let failed = Story::new()
        .when(ResetCounter { id: "c-1" })
        .outcome_on(&counters())
        .expect_err("no operator was provided");
    assert_eq!(failed.step(), 1);
    assert_eq!(
        failed.reason(),
        "When: ResetCounter needs the request context Operator, and was sent without it"
    );
}

/// Upstream: Story.test.ts "provideWith computes the service again for each command"
#[test]
#[story]
fn provide_with_computes_the_service_again_for_each_command() {
    let c1 = Counter::at("c-1");
    let turn = Cell::new(0);
    Story::new()
        .provide_with(move |_| {
            turn.set(turn.get() + 1);
            Ok(Operator(format!("op-{}", turn.get())))
        })
        .when(ResetCounter { id: "c-1" })
        .then(&c1, [CounterEvent::WasReset { by: "op-1" }])
        .when(ResetCounter { id: "c-1" })
        .then(&c1, [CounterEvent::WasReset { by: "op-2" }])
        .check_on(&counters());
}

/// Upstream: Story.test.ts "provideWith sees the command and the instances it is for"
#[test]
#[story]
fn provide_with_sees_the_command_and_the_instances_it_is_for() {
    Story::new()
        .provide_with(|sent| {
            let ids: Vec<&str> = sent.targets.iter().map(StreamRef::key).collect();
            Ok(Operator(format!("{}@{}", sent.command, ids.join(","))))
        })
        .when(ResetCounter { id: "c-1" })
        .then(&Counter::at("c-1"), [CounterEvent::WasReset { by: "ResetCounter@c-1" }])
        .when(ResetCounter { id: "c-2" })
        .then(&Counter::at("c-2"), [CounterEvent::WasReset { by: "ResetCounter@c-2" }])
        .check_on(&counters());
}

/// Upstream: Story.test.ts "provideWith gives each instance its own caller"
#[test]
#[story]
fn provide_with_gives_each_instance_its_own_caller() {
    Story::new()
        .provide_with(|sent| {
            Ok(Operator(if sent.targets[0].key() == "c-1" { "sam" } else { "guest" }.into()))
        })
        .when(ResetCounter { id: "c-1" })
        .then(&Counter::at("c-1"), [CounterEvent::WasReset { by: "sam" }])
        .when(ResetCounter { id: "c-2" })
        .rejected(NotAnOperator)
        .check_on(&counters());
}

/// Upstream: Story.test.ts "provideWith that fails fails the when it was computed for"
#[test]
#[story]
fn provide_with_that_fails_fails_the_when_it_was_computed_for() {
    let failed = Story::new()
        .provide_with(|_| Err::<Operator, _>("no session".to_string()))
        .given(&Counter::at("c-1"), [CounterEvent::Incremented { by: 1, total: 1 }])
        .when(ResetCounter { id: "c-1" })
        .outcome_on(&counters())
        .expect_err("no operator could be provided");
    assert_eq!(failed.step(), 3);
    assert_eq!(failed.reason(), "When: Operator could not be provided: no session");
}

/// Upstream: Story.test.ts "a later provide replaces a provideWith, and the other way round"
#[test]
#[story]
fn a_later_provide_replaces_a_provide_with_and_the_other_way_round() {
    let c1 = Counter::at("c-1");
    Story::new()
        .provide_with(|_| Ok(Operator("computed".into())))
        .provide(Operator("sam"))
        .when(ResetCounter { id: "c-1" })
        .then(&c1, [CounterEvent::WasReset { by: "sam" }])
        .provide_with(|_| Ok(Operator("computed".into())))
        .when(ResetCounter { id: "c-1" })
        .then(&c1, [CounterEvent::WasReset { by: "computed" }])
        .check_on(&counters());
}

/// Upstream: Story.test.ts "a failed story shows a provideWith step as computed at each when"
#[test]
#[story]
fn a_failed_story_shows_a_provide_with_step_as_computed_at_each_when() {
    let failed = Story::new()
        .provide_with(|_| Ok(Operator("sam".into())))
        .when(ResetCounter { id: "c-1" })
        .then(&Counter::at("c-1"), [CounterEvent::WasReset { by: "alex" }])
        .outcome_on(&counters())
        .expect_err("sam reset it");
    assert_eq!(failed.steps()[0].summary, "Operator = (computed at each when)");
    assert!(
        failed.to_string().contains("1 Provide    Operator = (computed at each when)"),
        "{failed}"
    );
}

/// Passed on by whoever holds it; who passes it is the request context it declares.
#[derive(Debug)]
pub struct Baton;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Held {
    pub by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum BatonEvent {
    Passed { by: String },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Pass;

impl Command for Pass {
    const NAME: &'static str = "Pass";
    type Rejection = Never;
    type Reply = ();
    type Context = Operator;
}

impl Aggregate for Baton {
    const NAME: &'static str = "Baton";
    type State = Held;
    type Event = BatonEvent;
    type Commands = Pass;
    fn evolve(_: Held, event: &BatonEvent, _: &Envelope<'_>) -> Held {
        let BatonEvent::Passed { by } = event;
        Held { by: Some(by.clone()) }
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new("OneOperatorPassesIt", |step| {
            step.before().by.is_none() || step.after() == step.before()
        })]
    }
}

impl Handles<Pass> for Baton {
    fn target(_: &Pass) -> String {
        "b-1".to_string()
    }
    fn decide(_: &Held, _: &Pass, cx: &Cx<'_, Operator>) -> Result<Vec<BatonEvent>, Never> {
        Ok(vec![BatonEvent::Passed { by: cx.context().0.clone() }])
    }
    fn reply(_: &Held, _: &Pass) {}
}

/// `Verify` sends each command with each value it is given of the context
/// the command declares, and the story it prints provides each before the
/// command sent with it, where it changes: pasted, it breaks the rule again.
#[test]
#[story]
fn verify_tries_each_value_of_a_context_and_its_story_provides_each() {
    let relay = InMemory::new(Model::builder("Relay").aggregate(Baton).build().unwrap());
    let not = Verify::new(&relay)
        .commands([act(Pass)])
        .provide(Operator("sam"))
        .provide(Operator("guest"))
        .walks(0, 0)
        .run()
        .expect_err("guest passes it after sam");
    assert_eq!(
        not.message,
        [
            "Baton.OneOperatorPassesIt (transition) is broken: Pass went from Baton/b-1 Held { by: Some(\"sam\") } to Baton/b-1 Held { by: Some(\"guest\") }",
            "  The sequence that breaks it, as a story:",
            "    Story::new()",
            "        .provide(Operator(\"sam\"))",
            "        .when(Pass)",
            "        .provide(Operator(\"guest\"))",
            "        .when(Pass)",
            "",
            "  ✗ Baton.OneOperatorPassesIt (transition): broken, looked at 10 times",
            "  6 sequences run",
        ]
        .join("\n")
    );
    // Pasted, it sends the second pass as guest.
    Story::new()
        .provide(Operator("sam"))
        .when(Pass)
        .provide(Operator("guest"))
        .when(Pass)
        .then(
            &Baton::at("b-1"),
            [BatonEvent::Passed { by: "sam" }, BatonEvent::Passed { by: "guest" }],
        )
        .check_on(&relay);
}
