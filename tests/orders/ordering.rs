//! Events concurrent work commits have no order: a `then` groups them with
//! `any_order` and `in_order`, which nest, and fails in the order that does
//! not hold.

use super::{StartTrial, Trial, TrialEvent, start, started, trial_started};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::{After, Scenario, StepStatus};

#[derive(Clone, Debug, PartialEq, Message)]
pub enum RegistryEvent {
    Recorded { trial: String },
    Admitted { trial: String },
}

pub struct Registry;

impl Aggregate for Registry {
    const NAME: &'static str = "Registry";
    type State = Vec<String>;
    type Event = RegistryEvent;
    type Commands = Write;
    fn evolve(mut state: Vec<String>, event: &RegistryEvent, _: &Envelope<'_>) -> Vec<String> {
        state.push(match event {
            RegistryEvent::Recorded { trial } => format!("recorded {trial}"),
            RegistryEvent::Admitted { trial } => format!("admitted {trial}"),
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

#[derive(Default)]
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
            .send(Write {
                event: RegistryEvent::Recorded {
                    trial: trigger.source.id().into(),
                },
            })
            .await;
    }
}

#[derive(Default)]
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
            .send(Write {
                event: RegistryEvent::Admitted {
                    trial: trigger.source.id().into(),
                },
            })
            .await;
    }
}

fn writers() -> Story {
    Story::new(
        Model::builder("Writers")
            .aggregate::<Trial>()
            .aggregate::<Registry>()
            .policy::<Recording>()
            .policy::<Admission>()
            .build()
            .unwrap(),
    )
}

#[test]
fn events_two_policies_write_have_no_order() {
    let (t1, all) = (Trial::at("t-1"), Registry::at("all"));
    writers()
        .scenario()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .then(
            &all,
            [any_order([
                RegistryEvent::Recorded {
                    trial: "t-1".into(),
                },
                RegistryEvent::Admitted {
                    trial: "t-1".into(),
                },
            ])],
        )
        .check();
}

#[test]
fn an_ordered_then_fails_in_the_order_it_does_not_hold() {
    let (t1, all) = (Trial::at("t-1"), Registry::at("all"));
    let failed = writers()
        .scenario()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .then(
            &all,
            [
                RegistryEvent::Recorded {
                    trial: "t-1".into(),
                },
                RegistryEvent::Admitted {
                    trial: "t-1".into(),
                },
            ],
        )
        .outcome()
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

#[test]
fn a_story_with_more_orders_than_it_checks_fails_at_its_end() {
    // Each start sets off two writes to the registry, in either order: nine
    // starts have 512 orders.
    fn registered<Last>(story: Scenario<Last>, n: usize) -> Scenario<After<StartTrial>> {
        let id = format!("t-{n}");
        story
            .when(start(&id))
            .then(&Trial::at(&id), [trial_started(&id)])
            .then(
                &Registry::at("all"),
                [any_order([
                    RegistryEvent::Recorded { trial: id.clone() },
                    RegistryEvent::Admitted { trial: id.clone() },
                ])],
            )
    }
    let failed = (1..9)
        .fold(registered(writers().scenario(), 0), registered)
        .outcome()
        .expect_err("more than 256 orders");
    assert_eq!(
        failed.reason(),
        "the story has more than 256 orders of concurrent work that commit to the same streams; split it into smaller stories"
    );
    assert_eq!((failed.step(), failed.steps().len()), (27, 27));
    assert!(
        (failed.steps().iter()).all(|step| step.status == StepStatus::Passed),
        "{failed}"
    );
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
fn groups_nest() {
    let all = Registry::at("all");
    let (r, a) = (
        |n: &str| RegistryEvent::Recorded { trial: n.into() },
        |n: &str| RegistryEvent::Admitted { trial: n.into() },
    );
    let history = [r("1"), a("2"), r("2"), a("1"), r("3")];
    let story = || {
        writers()
            .scenario()
            .when(Write { event: r("1") })
            .when(Write { event: a("2") })
            .when(Write { event: r("2") })
            .when(Write { event: a("1") })
            .when(Write { event: r("3") })
    };
    story().then(&all, history.clone()).check();
    story()
        .then(
            &all,
            [
                any_order([in_order([r("1"), r("2")]), in_order([a("2"), a("1")])]),
                r("3").into(),
            ],
        )
        .check();
    let failed = story()
        .then(
            &all,
            [
                any_order([in_order([r("2"), r("1")]), in_order([a("2"), a("1")])]),
                r("3").into(),
            ],
        )
        .outcome()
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
        .then(&all, [r("1"), a("2")])
        .outcome()
        .expect_err("three more events");
    assert_eq!(
        failed.reason(),
        "committed events no step asserts (assert them with then): Registry/all: Recorded { trial: \"2\" }, Admitted { trial: \"1\" }, Recorded { trial: \"3\" } (from step 3)"
    );
}
