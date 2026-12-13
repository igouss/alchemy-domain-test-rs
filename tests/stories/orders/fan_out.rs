//! Fan-out: one event reaches several policies at once, and they run in as
//! many orders as their writes to common streams make.

use super::ordering::{Registry, Write, recorded};
use super::{Trial, TrialEvent, start, started, trial_started};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::story::StepStatus;
use alchemy_domain_test::{
    Aggregate, Block, Effects, InMemory, Model, Policy, Reacts, Story, Trigger, story,
};
use std::cell::Cell;
use std::rc::Rc;

const FANS: [&str; 6] = ["Fan0", "Fan1", "Fan2", "Fan3", "Fan4", "Fan5"];

/// One of six policies on a started trial: it writes nothing, or records on
/// the one registry.
struct Fan<const N: usize> {
    writes: bool,
}

impl<const N: usize> Block for Fan<N> {
    const NAME: &'static str = FANS[N];
}

impl<const N: usize> Policy for Fan<N> {
    type Sources = (Trial,);
}

impl<const N: usize> Reacts<Trial> for Fan<N> {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if self.writes {
            let _ = cx.send(Write { event: recorded(trigger.source.id()) }).await;
        }
    }
}

fn fans(writes: bool) -> InMemory {
    InMemory::new(
        Model::builder("FanModel")
            .aggregate(Trial)
            .aggregate(Registry)
            .policy(move |_| Fan::<0> { writes })
            .policy(move |_| Fan::<1> { writes })
            .policy(move |_| Fan::<2> { writes })
            .policy(move |_| Fan::<3> { writes })
            .policy(move |_| Fan::<4> { writes })
            .policy(move |_| Fan::<5> { writes })
            .build()
            .unwrap(),
    )
}

/// Upstream: StoryOrder.test.ts "policies that commit to no common stream run in one order"
#[test]
#[story]
fn policies_that_commit_to_no_common_stream_run_in_one_order() {
    let t1 = Trial::at("t-1");
    let runs = Rc::new(Cell::new(0));
    let ran = runs.clone();
    Story::new()
        .when(start("t-1"))
        .state_is(&t1, move |_| {
            ran.set(ran.get() + 1);
            true
        })
        .then(&t1, [trial_started("t-1")])
        .check_on(&fans(false));
    assert_eq!(runs.get(), 1);
}

/// Upstream: StoryOrder.test.ts "too many orders on one stream fail the story instead of checking some"
#[test]
#[story]
fn too_many_orders_on_one_stream_fail_the_story_instead_of_checking_some() {
    let failed = Story::new()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .then(
            &Registry::at("all"),
            [
                recorded("t-1"),
                recorded("t-1"),
                recorded("t-1"),
                recorded("t-1"),
                recorded("t-1"),
                recorded("t-1"),
            ],
        )
        .outcome_on(&fans(true))
        .expect_err("six writers have 720 orders");
    assert_eq!(
        failed.reason(),
        "the story has more than 256 orders of concurrent work that commit to the same streams; split it into smaller stories"
    );
    assert_eq!((failed.step(), failed.steps().len()), (3, 3));
    assert!((failed.steps().iter()).all(|step| step.status == StepStatus::Passed), "{failed}");
    assert_snapshot!(
        "too_many_orders_on_one_stream_fail_the_story_instead_of_checking_some",
        failed.to_string()
    );
}
