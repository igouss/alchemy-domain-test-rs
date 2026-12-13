//! A model defined at run time and its typed twin: one story, written by
//! name and by type, fails with the same text at the same step.

use super::{counter, msg, of, recording};
use crate::dynamic::{AggregateSpec, Fault, Halt, ModelSpec, Val};
use crate::snapshot::assert_snapshot;
use crate::story::DynStory;
use crate::story::StoryFailure;
use crate::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Message, Model, Replies, Story,
    story,
};

#[derive(Clone, Debug, PartialEq, Message)]
enum CounterEvent {
    Added(i64),
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct Count(i64);

#[derive(Debug, Block)]
struct Counter;

impl Aggregate for Counter {
    type State = Count;
    type Event = CounterEvent;
    type Commands = Add;
    fn evolve(state: Count, event: &CounterEvent, _: &Envelope<'_>) -> Count {
        let CounterEvent::Added(n) = event;
        Count(state.0 + n)
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotPositive, reply = Count)]
struct Add {
    id: String,
    n: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
struct NotPositive(i64);

impl Handles<Add> for Counter {
    fn target(command: &Add) -> String {
        command.id.clone()
    }
    fn decide(_: &Count, command: &Add, _: &Cx<'_>) -> Result<Vec<CounterEvent>, NotPositive> {
        if command.n <= 0 {
            return Err(NotPositive(command.n));
        }
        Ok(vec![CounterEvent::Added(command.n)])
    }
}

impl Replies<Add> for Counter {
    fn reply(count: &Count, _: &Add) -> Count {
        count.clone()
    }
}

fn typed() -> InMemory {
    InMemory::new(Model::builder("Counter").aggregate(Counter).build().expect("a model"))
}

/// The same counter, defined at run time.
fn by_name() -> InMemory {
    let count = AggregateSpec::new(
        "Counter",
        msg("Count", "", 0),
        |state: &mut Val, event: &Val, _: &_| {
            let n = of(event).n;
            let state =
                state.make_mut::<super::Msg>().ok_or_else(|| Fault::new("another state"))?;
            state.n += n;
            Ok(())
        },
    );
    let model = ModelSpec::new("Counter")
        .aggregate(count.events(["Added"]).command(recording("Add", "Added")));
    InMemory::new(model.build().expect("the model is well defined"))
}

fn failed_by_name(story: &DynStory) -> StoryFailure {
    match story.outcome_on(&by_name()) {
        Err(Halt::Failed(failure)) => failure,
        other => panic!("expected the story to fail, got {other:?}"),
    }
}

fn why(failure: &StoryFailure) -> (usize, String) {
    (failure.step(), failure.reason())
}

#[test]
#[story]
fn a_story_by_name_fails_as_its_typed_twin_does() {
    let c1 = Counter::at("c-1");
    let typed_then = Story::new()
        .given(&c1, [CounterEvent::Added(1)])
        .when(Add { id: "c-1", n: 2 })
        .then(&c1, [CounterEvent::Added(3)]);
    let then = DynStory::new()
        .given(&counter(), [msg("Added", "c-1", 1)])
        .when(msg("Add", "c-1", 2))
        .then(&counter(), [msg("Added", "c-1", 3)]);
    let typed_replied = Story::new().when(Add { id: "c-1", n: 2 }).replied(Count(9));
    let replied = DynStory::new().when(msg("Add", "c-1", 2)).replied(msg("Count", "", 9));
    let typed_rejected = Story::new().when(Add { id: "c-1", n: 0 }).rejected(NotPositive(1));
    let rejected =
        DynStory::new().when(msg("Add", "c-1", 0)).rejected(msg("NotPositive", "c-1", 1));
    let typed_failures = [
        typed_then.outcome_on(&typed()),
        typed_replied.outcome_on(&typed()),
        typed_rejected.outcome_on(&typed()),
    ]
    .map(|outcome| why(&outcome.expect_err("the typed story fails")));
    let failures = [then, replied, rejected].map(|story| why(&failed_by_name(&story)));
    assert_eq!(failures, typed_failures);
    let reasons = typed_failures.map(|(step, reason)| format!("step {step}: {reason}"));
    assert_snapshot!("a_story_by_name_fails_as_its_typed_twin_does", reasons.join("\n"));
}
