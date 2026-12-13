//! A run waiting on a call holds its instance's turn (InMemory.test.ts): the runs queued behind it
//! wait, and once it is answered the next runs before a later one, before the step settles.

use alchemy_domain_test::saga::Operation;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
enum DoorEvent {
    Knocked { step: String },
}

#[derive(Block)]
struct Door;

impl Aggregate for Door {
    type State = ();
    type Event = DoorEvent;
    type Commands = Knock;
    fn evolve((): (), _: &DoorEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Knock {
    id: String,
    step: String,
}

impl Handles<Knock> for Door {
    fn target(command: &Knock) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Knock, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Infallible> {
        Ok(vec![DoorEvent::Knocked { step: cmd.step.clone() }])
    }
    fn reply((): &(), _: &Knock) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
enum CounterEvent {
    Stepped { step: String },
}

#[derive(Block)]
struct Counter;

impl Aggregate for Counter {
    type State = ();
    type Event = CounterEvent;
    type Commands = Step;
    fn evolve((): (), _: &CounterEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Step {
    id: String,
    step: String,
}

impl Handles<Step> for Counter {
    fn target(command: &Step) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Step, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(vec![CounterEvent::Stepped { step: cmd.step.clone() }])
    }
    fn reply((): &(), _: &Step) {}
}

/// The gate a knock waits at before it is answered.
#[derive(Clone, Debug, PartialEq, Message)]
struct Gate {
    step: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Opened;

impl Operation for Gate {
    const SYSTEM: &'static str = "Gates";
    const NAME: &'static str = "pass";
    type Output = Opened;
    type Error = Infallible;
}

/// Answers each knock with a step on the door's counter; the first and the third wait at a gate
/// first.
#[derive(Policy)]
#[policy(sources(Door))]
struct Answer;

impl Reacts<Door> for Answer {
    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let DoorEvent::Knocked { step } = trigger.event;
        if step != "second" {
            let Ok(Opened) = cx.call(Gate { step: step.clone() }).await;
        }
        let Ok(_) = cx.send(Step { id: trigger.source.id().into(), step }).await;
    }
}

/// Upstream: InMemory.test.ts "a run handed a lock runs before a later one, and is not idle until it has run"
#[test]
#[story]
fn a_run_handed_its_turn_runs_before_a_later_one_and_the_step_waits_for_it() {
    let model = Model::builder("Doors").aggregate(Door).aggregate(Counter).policy(|_| Answer);
    let (door, counter) = (Door::at("d-1"), Counter::at("d-1"));
    Story::new()
        .when(Knock { id: "d-1", step: "first" })
        .then(&door, [DoorEvent::Knocked { step: "first" }])
        .call(Gate { step: "first" })
        .when(Knock { id: "d-1", step: "second" })
        .then(&door, [DoorEvent::Knocked { step: "second" }])
        .then_nothing(&counter)
        .when(Knock { id: "d-1", step: "third" })
        .then(&door, [DoorEvent::Knocked { step: "third" }])
        .succeed::<Gate>(Opened)
        .then(
            &counter,
            [CounterEvent::Stepped { step: "first" }, CounterEvent::Stepped { step: "second" }],
        )
        .call(Gate { step: "third" })
        .succeed::<Gate>(Opened)
        .then(&counter, [CounterEvent::Stepped { step: "third" }])
        .check_on(&InMemory::new(model.build().unwrap()).stub::<Gate>());
}
