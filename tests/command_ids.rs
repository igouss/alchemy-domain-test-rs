//! The id a command is sent under (upstream's `commandId`): what `decide`
//! sees of it (`DecideContext.commandId`, and an aggregate's `version`),
//! and sending one command twice under one id, from a story's `when` and
//! from a policy: answered its first receipt, decided no more; another
//! command under it is not applied (`CommandIdReused`).

use alchemy_domain_test::aggregate::Refused;
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CounterEvent {
    /// What was added, the id the command was sent under, and the version
    /// the instance was at before it.
    Added {
        by: i64,
        command_id: String,
        version: i64,
    },
}

#[derive(Debug)]
pub struct Counter;
impl Aggregate for Counter {
    const NAME: &'static str = "Counter";
    type State = i64;
    type Event = CounterEvent;
    type Commands = Add;
    fn evolve(total: i64, event: &CounterEvent, _: &Envelope<'_>) -> i64 {
        let CounterEvent::Added { by, .. } = event;
        total + by
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Add {
    pub id: String,
    pub by: i64,
}
impl Command for Add {
    const NAME: &'static str = "Add";
    type Rejection = Never;
    type Reply = i64;
}
impl Handles<Add> for Counter {
    fn target(command: &Add) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, add: &Add, cx: &Cx<'_>) -> Result<Vec<CounterEvent>, Never> {
        Ok(vec![CounterEvent::Added {
            by: add.by,
            command_id: cx.command_id().into(),
            version: cx.version().map_or(-1, Int::get),
        }])
    }
    fn reply(total: &i64, _: &Add) -> i64 {
        *total
    }
}

/// On each addition to `c-1`, adds ten times as much to `c-2`, always
/// under the id `echo`; when that id is taken by another command, adds 0 to
/// `reused` instead.
#[derive(Debug, Default)]
pub struct Echo;
impl Policy for Echo {
    const NAME: &'static str = "Echo";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Counter>();
    }
}
impl Reacts<Counter> for Echo {
    fn reacts_to(_: &CounterEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Counter>) {
        let CounterEvent::Added { by, .. } = trigger.event;
        if trigger.source.id() != "c-1" {
            return;
        }
        let echo = Add {
            id: "c-2".into(),
            by: by * 10,
        };
        if let Err(Refused::CommandIdReused(_)) = cx.send_as("echo", echo).await {
            let _ = cx
                .send(Add {
                    id: "reused".into(),
                    by: 0,
                })
                .await;
        }
    }
}

fn story() -> Story {
    Story::new(
        Model::builder("Counters")
            .aggregate::<Counter>()
            .policy::<Echo>()
            .build()
            .unwrap(),
    )
}

fn added(by: i64, command_id: &str, version: i64) -> CounterEvent {
    CounterEvent::Added {
        by,
        command_id: command_id.into(),
        version,
    }
}

fn add(id: &str, by: i64) -> Add {
    Add { id: id.into(), by }
}

#[test]
fn decide_sees_the_id_a_command_is_sent_under_and_its_instances_version() {
    story()
        .scenario()
        .when(add("c-3", 1))
        .then(&Counter::at("c-3"), [added(1, "story:1", 0)])
        .when_as("mine", add("c-3", 2))
        .then(&Counter::at("c-3"), [added(2, "mine", 1)])
        .check();
}

#[test]
fn a_command_sent_again_under_its_id_is_answered_its_first_receipt_and_decided_no_more() {
    story()
        .scenario()
        .when_as("first", add("c-1", 1))
        .then(&Counter::at("c-1"), [added(1, "first", 0)])
        .then(&Counter::at("c-2"), [added(10, "echo", 0)])
        .when_as("first", add("c-1", 1))
        .replied(1)
        // Nothing is committed again, so the policy does not run again.
        .then_nothing(&Counter::at("c-1"))
        .then_nothing(&Counter::at("c-2"))
        .check();
}

#[test]
fn another_command_under_a_taken_id_is_not_applied_and_is_rejected_as_reused() {
    story()
        .scenario()
        .when_as("mine", add("c-3", 1))
        .when_as("mine", add("c-3", 5))
        .reused("mine")
        .then(&Counter::at("c-3"), [added(1, "mine", 0)])
        .check();
    let failed = story()
        .scenario()
        .when_as("mine", add("c-3", 1))
        .when_as("mine", add("c-3", 5))
        .outcome()
        .expect_err("the reuse is a rejection no step asserts");
    assert_eq!(
        failed.reason(),
        "the command was rejected with CommandIdReused, which no step asserts"
    );
}

#[test]
fn a_policy_sends_under_an_id_of_its_own_once_and_learns_when_another_command_took_it() {
    story()
        .scenario()
        .when(add("c-1", 1))
        .then(&Counter::at("c-1"), [added(1, "story:1", 0)])
        .then(&Counter::at("c-2"), [added(10, "echo", 0)])
        // The same command under `echo`: answered its first receipt.
        .when(add("c-1", 1))
        .then(&Counter::at("c-1"), [added(1, "story:4", 1)])
        .then_nothing(&Counter::at("c-2"))
        .then_nothing(&Counter::at("reused"))
        // Another command under `echo`: not applied.
        .when(add("c-1", 2))
        .then(&Counter::at("c-1"), [added(2, "story:8", 2)])
        .then_nothing(&Counter::at("c-2"))
        .then(
            &Counter::at("reused"),
            [added(0, "policy Echo ← Added (Counter/c-1#3):1", 0)],
        )
        .check();
}
