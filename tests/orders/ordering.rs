//! Events concurrent work commits have no order: a story runs every order of
//! the writers to one stream, and a `then` groups their events with
//! `any_order` and `in_order`, which nest, and fails in the order that does
//! not hold. Upstream's two writers (StoryOrder.test.ts) are a saga step and
//! a policy; here they are two policies on a started trial.

use super::{StartTrial, Trial, TrialEvent, start, started, trial_started};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::{After, StepStatus, WhiteBox};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum RegistryEvent {
    Recorded {
        trial: String,
    },
    Admitted {
        trial: String,
    },
    /// How many events the registry had when it was counted: depends on
    /// what committed first.
    Counted {
        seen: usize,
    },
}

pub struct Registry;

impl Aggregate for Registry {
    const NAME: &'static str = "Registry";
    type State = Vec<String>;
    type Event = RegistryEvent;
    type Commands = (Write, Count, Batch);
    fn evolve(mut state: Vec<String>, event: &RegistryEvent, _: &Envelope<'_>) -> Vec<String> {
        state.push(match event {
            RegistryEvent::Recorded { trial } => format!("recorded {trial}"),
            RegistryEvent::Admitted { trial } => format!("admitted {trial}"),
            RegistryEvent::Counted { seen } => format!("counted {seen}"),
        });
        state
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Write {
    pub event: RegistryEvent,
}

impl Command for Write {
    const NAME: &'static str = "Write";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Write> for Registry {
    fn target(_: &Write) -> String {
        "all".into()
    }
    fn decide(_: &Vec<String>, command: &Write, _: &Cx<'_>) -> Result<Vec<RegistryEvent>, Never> {
        Ok(vec![command.event.clone()])
    }
    fn reply(_: &Vec<String>, _: &Write) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Count;

impl Command for Count {
    const NAME: &'static str = "Count";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Count> for Registry {
    fn target(_: &Count) -> String {
        "all".into()
    }
    fn decide(seen: &Vec<String>, _: &Count, _: &Cx<'_>) -> Result<Vec<RegistryEvent>, Never> {
        Ok(vec![RegistryEvent::Counted { seen: seen.len() }])
    }
    fn reply(_: &Vec<String>, _: &Count) {}
}

/// Records, admits and records again, in one decision.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Batch;

impl Command for Batch {
    const NAME: &'static str = "Batch";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Batch> for Registry {
    fn target(_: &Batch) -> String {
        "all".into()
    }
    fn decide(_: &Vec<String>, _: &Batch, _: &Cx<'_>) -> Result<Vec<RegistryEvent>, Never> {
        Ok(vec![recorded("b"), admitted("b"), recorded("b")])
    }
    fn reply(_: &Vec<String>, _: &Batch) {}
}

pub struct Recording;

impl Policy for Recording {
    const NAME: &'static str = "Recording";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for Recording {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        let _ = cx
            .send(Write { event: RegistryEvent::Recorded { trial: trigger.source.id().into() } })
            .await;
    }
}

pub struct Admission;

impl Policy for Admission {
    const NAME: &'static str = "Admission";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for Admission {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        let _ = cx
            .send(Write { event: RegistryEvent::Admitted { trial: trigger.source.id().into() } })
            .await;
    }
}

/// Counts the registry: what it sees depends on whether `Admission` wrote first.
pub struct Counting;

impl Policy for Counting {
    const NAME: &'static str = "Counting";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for Counting {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, _: Trigger<Trial>) {
        let _ = cx.send(Count).await;
    }
}

fn writers() -> InMemory {
    InMemory::new(
        Model::builder("Writers")
            .aggregate(Trial)
            .aggregate(Registry)
            .policy(|_| Recording)
            .policy(|_| Admission)
            .build()
            .unwrap(),
    )
}

fn counting() -> InMemory {
    InMemory::new(
        Model::builder("Counting")
            .aggregate(Trial)
            .aggregate(Registry)
            .policy(|_| Counting)
            .policy(|_| Admission)
            .build()
            .unwrap(),
    )
}

/// Upstream: StoryOrder.test.ts "a story runs each order of two writers to one stream"
#[test]
#[story]
fn a_story_runs_each_order_of_two_writers_to_one_stream() {
    let (t1, all) = (Trial::at("t-1"), Registry::at("all"));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let saw = seen.clone();
    Story::new()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .state_is(&all, move |registry| {
            saw.borrow_mut().push(registry.join(" → "));
            true
        })
        .then(
            &all,
            [any_order([
                RegistryEvent::Recorded { trial: "t-1" },
                RegistryEvent::Admitted { trial: "t-1" },
            ])],
        )
        .check_on(&writers());
    assert_eq!(*seen.borrow(), ["recorded t-1 → admitted t-1", "admitted t-1 → recorded t-1"]);
}

/// Upstream: StoryOrder.test.ts "an ordered then fails, every time, in the order it does not hold"
#[test]
#[story]
fn an_ordered_then_fails_every_time_in_the_order_it_does_not_hold() {
    let (t1, all) = (Trial::at("t-1"), Registry::at("all"));
    for _ in 0..5 {
        let failed = Story::new()
            .when(start("t-1"))
            .then(&t1, [trial_started("t-1")])
            .then(
                &all,
                [
                    RegistryEvent::Recorded { trial: "t-1" },
                    RegistryEvent::Admitted { trial: "t-1" },
                ],
            )
            .outcome_on(&writers())
            .expect_err("one order breaks it");
        assert_eq!(
            failed.order(),
            [
                "policy Admission ← TrialStarted (Trial/t-1#1) ran before policy Recording ← TrialStarted (Trial/t-1#1)"
            ]
        );
        assert_eq!(
            failed.reason(),
            "Then: on Registry/all\n  expected [Recorded { trial: \"t-1\" }, Admitted { trial: \"t-1\" }]\n  actual   [Admitted { trial: \"t-1\" }, Recorded { trial: \"t-1\" }]\n  The same events, in another order. 2 different commands wrote them in step 1; if the model does not order them, wrap them in any_order(...)\n  in another order of concurrent work: policy Admission ← TrialStarted (Trial/t-1#1) ran before policy Recording ← TrialStarted (Trial/t-1#1)"
        );
    }
}

/// Upstream: StoryOrder.test.ts "an outcome that depends on the order fails in the order that changes it"
#[test]
#[story]
fn an_outcome_that_depends_on_the_order_fails_in_the_order_that_changes_it() {
    let failed = Story::new()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .then(
            &Registry::at("all"),
            [any_order([
                RegistryEvent::Counted { seen: 0 },
                RegistryEvent::Admitted { trial: "t-1" },
            ])],
        )
        .outcome_on(&counting())
        .expect_err("admitted first, the count sees it");
    assert_eq!(
        failed.reason(),
        "Then: on Registry/all\n  expected [any_order(Counted { seen: 0 }, Admitted { trial: \"t-1\" })]\n  actual   [Admitted { trial: \"t-1\" }, Counted { seen: 1 }]\n  in another order of concurrent work: policy Admission ← TrialStarted (Trial/t-1#1) ran before policy Counting ← TrialStarted (Trial/t-1#1)"
    );
    assert_eq!(failed.order().len(), 1);
}

/// Upstream: StoryOrder.test.ts "anyOrder matches payloads, not just tags"
#[test]
#[story]
fn any_order_matches_payloads_not_just_tags() {
    let failed = Story::new()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .then(
            &Registry::at("all"),
            [any_order([
                RegistryEvent::Recorded { trial: "t-1" },
                RegistryEvent::Admitted { trial: "other" },
            ])],
        )
        .outcome_on(&writers())
        .expect_err("no trial is other");
    assert_eq!(
        failed.reason(),
        "Then: on Registry/all\n  expected [any_order(Recorded { trial: \"t-1\" }, Admitted { trial: \"other\" })]\n  actual   [Recorded { trial: \"t-1\" }, Admitted { trial: \"t-1\" }]"
    );
    // It fails in the first order already.
    assert_eq!(failed.order(), Vec::<String>::new());
}

/// Upstream: StoryOrder.test.ts "inOrder inside anyOrder lets other events interleave"
#[test]
#[story]
fn in_order_inside_any_order_lets_other_events_interleave() {
    Story::new()
        .when(Batch)
        .then(
            &Registry::at("all"),
            [any_order((in_order([recorded("b"), recorded("b")]), admitted("b")))],
        )
        .check_on(&writers());
}

/// Upstream: StoryOrder.test.ts "inOrder inside anyOrder still holds its own order"
#[test]
#[story]
fn in_order_inside_any_order_still_holds_its_own_order() {
    let failed = Story::new()
        .when(Batch)
        .then(
            &Registry::at("all"),
            [any_order([in_order([admitted("b"), recorded("b"), recorded("b")])])],
        )
        .outcome_on(&writers())
        .expect_err("recorded comes first");
    // One command wrote all three, so its order is defined: no hint.
    assert_eq!(
        failed.reason(),
        "Then: on Registry/all\n  expected [any_order(in_order(Admitted { trial: \"b\" }, Recorded { trial: \"b\" }, Recorded { trial: \"b\" }))]\n  actual   [Recorded { trial: \"b\" }, Admitted { trial: \"b\" }, Recorded { trial: \"b\" }]"
    );
}

/// Upstream: StoryOrder.test.ts "anyOrder counts each event once"
#[test]
#[story]
fn any_order_counts_each_event_once() {
    let failed = Story::new()
        .when(Batch)
        .then(&Registry::at("all"), [any_order([recorded("b"), recorded("b"), recorded("b")])])
        .outcome_on(&writers())
        .expect_err("two were recorded");
    assert!(failed.reason().starts_with("Then: on Registry/all\n"), "{failed}");
}

/// Upstream: StoryOrder.test.ts "a group consumes its events, and later steps assert the rest"
#[test]
#[story]
fn a_group_consumes_its_events_and_later_steps_assert_the_rest() {
    let all = Registry::at("all");
    Story::new()
        .when(Batch)
        .then(&all, [any_order([admitted("b"), recorded("b")])])
        .then(&all, [recorded("b")])
        .check_on(&writers());
}

/// Upstream: StoryOrder.test.ts "events a group leaves unasserted fail the story at the end"
#[test]
#[story]
fn events_a_group_leaves_unasserted_fail_the_story_at_the_end() {
    let failed = Story::new()
        .when(Batch)
        .then(&Registry::at("all"), [any_order([admitted("b"), recorded("b")])])
        .outcome_on(&writers())
        .expect_err("one Recorded is left");
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Registry/all: Recorded { trial: \"b\" } (from step 1)"
    );
}

#[test]
#[story]
fn a_story_with_more_orders_than_it_checks_fails_at_its_end() {
    // Each start sets off two writes to the registry, in either order: nine
    // starts have 512 orders.
    fn registered<R, L>(story: Story<R, L>, n: usize) -> Story<WhiteBox, After<StartTrial>> {
        let id = format!("t-{n}");
        story.when(start(&id)).then(&Trial::at(&id), [trial_started(&id)]).then(
            &Registry::at("all"),
            [any_order([
                RegistryEvent::Recorded { trial: id.clone() },
                RegistryEvent::Admitted { trial: id.clone() },
            ])],
        )
    }
    let failed = (1..9)
        .fold(registered(Story::new(), 0), registered)
        .outcome_on(&writers())
        .expect_err("more than 256 orders");
    assert_eq!(
        failed.reason(),
        "the story has more than 256 orders of concurrent work that commit to the same streams; split it into smaller stories"
    );
    assert_eq!((failed.step(), failed.steps().len()), (27, 27));
    assert!((failed.steps().iter()).all(|step| step.status == StepStatus::Passed), "{failed}");
    let shown = failed.to_string();
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(
        (lines[1], lines[2], lines[lines.len() - 1]),
        (
            "",
            "  ✓  1 When       StartTrial { id: \"t-0\", email: \"t-0@example.com\" }",
            "  ✗    end"
        ),
        "{shown}"
    );
}

#[test]
#[story]
fn groups_nest() {
    let all = Registry::at("all");
    let history = [recorded("1"), admitted("2"), recorded("2"), admitted("1"), recorded("3")];
    let story = || {
        Story::new()
            .when(Write { event: recorded("1") })
            .when(Write { event: admitted("2") })
            .when(Write { event: recorded("2") })
            .when(Write { event: admitted("1") })
            .when(Write { event: recorded("3") })
    };
    story().then(&all, history.clone()).check_on(&writers());
    story()
        .then(
            &all,
            (
                any_order([
                    in_order([recorded("1"), recorded("2")]),
                    in_order([admitted("2"), admitted("1")]),
                ]),
                recorded("3"),
            ),
        )
        .check_on(&writers());
    let failed = story()
        .then(
            &all,
            (
                any_order([
                    in_order([recorded("2"), recorded("1")]),
                    in_order([admitted("2"), admitted("1")]),
                ]),
                recorded("3"),
            ),
        )
        .outcome_on(&writers())
        .expect_err("r2 is not before r1");
    assert_eq!(
        failed.to_string(),
        [
            "Then: on Registry/all",
            "  expected [any_order(in_order(Recorded { trial: \"2\" }, Recorded { trial: \"1\" }), in_order(Admitted { trial: \"2\" }, Admitted { trial: \"1\" })), Recorded { trial: \"3\" }]",
            "  actual   [Recorded { trial: \"1\" }, Admitted { trial: \"2\" }, Recorded { trial: \"2\" }, Admitted { trial: \"1\" }, Recorded { trial: \"3\" }]",
            "",
            "  ✓ 1 When       Write { event: Recorded { trial: \"1\" } }",
            "  ✓ 2 When       Write { event: Admitted { trial: \"2\" } }",
            "  ✓ 3 When       Write { event: Recorded { trial: \"2\" } }",
            "  ✓ 4 When       Write { event: Admitted { trial: \"1\" } }",
            "  ✓ 5 When       Write { event: Recorded { trial: \"3\" } }",
            "  ✗ 6 Then       Registry/all: expected any_order(in_order(Recorded { trial: \"2\" }, Recorded { trial: \"1\" }), in_order(…",
            "                               got      Recorded { trial: \"1\" }, Admitted { trial: \"2\" }, Recorded { trial: \"2\" }, Admi…",
            "  events so far",
            "    Registry/all: Recorded → Admitted → Recorded → Admitted → Recorded",
        ]
        .join("\n")
    );
    let failed = story()
        .then(&all, [recorded("1"), admitted("2")])
        .outcome_on(&writers())
        .expect_err("three more events");
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Registry/all: Recorded { trial: \"2\" }, Admitted { trial: \"1\" }, Recorded { trial: \"3\" } (from step 3)"
    );
}

pub fn recorded(trial: &str) -> RegistryEvent {
    RegistryEvent::Recorded { trial: trial.into() }
}

fn admitted(trial: &str) -> RegistryEvent {
    RegistryEvent::Admitted { trial: trial.into() }
}
