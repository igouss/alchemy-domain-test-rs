//! Interrupting a saga run (upstream's `run.interrupt`, Saga.ts; the
//! in-memory engine's `interrupt`, InMemoryWorkflows.ts): it stops where it
//! waits and ends `Interrupted`, which is no death; a run not started, or
//! ended, is left as it is; what waits for its result is interrupted too.

use alchemy_domain_test::host::{Host, SagaError, block_on};
use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::saga::SagaExpected;
use alchemy_domain_test::story::{After, WhiteBox};

#[derive(Clone, Debug, PartialEq, Message)]
pub enum DoorEvent {
    Opened,
    Stopped,
}

/// A door: opening it starts a run that waits; stopping it interrupts the run.
#[derive(Debug)]
pub struct Door;
impl Aggregate for Door {
    const NAME: &'static str = "Door";
    type State = ();
    type Event = DoorEvent;
    type Commands = (Open, Stop);
    fn evolve((): (), _: &DoorEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Open {
    pub id: String,
}
impl Command for Open {
    const NAME: &'static str = "Open";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Open> for Door {
    fn target(command: &Open) -> String {
        command.id.clone()
    }
    fn decide((): &(), _: &Open, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Never> {
        Ok(vec![DoorEvent::Opened])
    }
    fn reply((): &(), _: &Open) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Stop {
    pub id: String,
}
impl Command for Stop {
    const NAME: &'static str = "Stop";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<Stop> for Door {
    fn target(command: &Stop) -> String {
        command.id.clone()
    }
    fn decide((): &(), _: &Stop, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Never> {
        Ok(vec![DoorEvent::Stopped])
    }
    fn reply((): &(), _: &Stop) {}
}

/// What a run waits for.
#[derive(Debug)]
pub struct Go;
impl Signal for Go {
    const NAME: &'static str = "go";
    type Value = String;
}

/// Waits to be told to go: what it was told is its output.
#[derive(Clone, Copy, Debug)]
pub struct Waiting;
impl Saga for Waiting {
    const NAME: &'static str = "Waiting";
    type Input = ();
    type Output = String;
    type Rejection = Never;
}

impl Executes<Waiting> for Waiting {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<String, Never> {
        Ok(cx.wait(Go).await)
    }
}

/// A gate the run asks before it waits.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Check {
    pub id: String,
}
impl Operation for Check {
    const SYSTEM: &'static str = "Gate";
    const NAME: &'static str = "check";
    type Output = bool;
    type Error = Never;
}

/// Asks the gate, then waits to be told to go.
#[derive(Clone, Copy, Debug)]
pub struct Asking;
impl Saga for Asking {
    const NAME: &'static str = "Asking";
    type Input = ();
    type Output = String;
    type Rejection = Never;
}

impl Executes<Asking> for Asking {
    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<String, Never> {
        let _ = cx.call(Check { id: key }).await;
        Ok(cx.wait(Go).await)
    }
}

/// Starts a `Waiting` run, and waits for its result.
#[derive(Clone, Copy, Debug)]
pub struct Outer;
impl Saga for Outer {
    const NAME: &'static str = "Outer";
    type Input = ();
    type Output = String;
    type Rejection = Never;
}

impl Executes<Outer> for Outer {
    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<String, Never> {
        cx.start(Waiting, key, ()).await.result().await
    }
}

/// Starts a run of `S` when a door opens, and interrupts it when it stops.
#[derive(Debug)]
pub struct Steering<S>(S);
impl<S: Saga<Input = ()> + Copy> Policy for Steering<S> {
    const NAME: &'static str = "Steering";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Door>();
    }
}
impl<S: Saga<Input = ()> + Copy> Reacts<Door> for Steering<S> {
    fn reacts_to(_: &DoorEvent) -> bool {
        true
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let id = trigger.source.id();
        match trigger.event {
            DoorEvent::Opened => drop(cx.start(self.0, id, ()).await),
            DoorEvent::Stopped => cx.saga(self.0, id).await.interrupt(),
        }
    }
}

/// Waits for the `Waiting` run of an opened door.
#[derive(Debug)]
pub struct Awaiting;
impl Policy for Awaiting {
    const NAME: &'static str = "Awaiting";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Door>();
    }
}
impl Reacts<Door> for Awaiting {
    fn reacts_to(event: &DoorEvent) -> bool {
        matches!(event, DoorEvent::Opened)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let _ = cx.saga(Waiting, trigger.source.id()).await.result().await;
    }
}

fn doors<S: Saga<Input = ()> + Executes<S> + Copy>(saga: S, model: ModelBuilder) -> InMemory {
    InMemory::new(
        model
            .aggregate(Door)
            .policy(move |_| Steering(saga))
            .saga(saga, move |_| saga)
            .build()
            .unwrap(),
    )
}

fn waiting() -> InMemory {
    doors(Waiting, Model::builder("Doors"))
}

fn d1() -> Ref<Door> {
    Door::at("d-1")
}

/// A door opened, its run waiting, and the door stopped.
fn stopped() -> Story<WhiteBox, After<Stop>> {
    Story::new()
        .when(Open { id: "d-1".into() })
        .then(&d1(), [DoorEvent::Opened])
        .saga(Waiting, "d-1", SagaStatus::Running)
        .when(Stop { id: "d-1".into() })
        .then(&d1(), [DoorEvent::Stopped])
}

#[test]
fn an_interrupted_run_stops_where_it_waits_and_the_story_need_not_assert_it() {
    stopped()
        .saga(Waiting, "d-1", SagaStatus::Interrupted)
        // A signal after the run ended changes nothing.
        .signal(Waiting, "d-1", Go, "too late")
        .saga(Waiting, "d-1", SagaStatus::Interrupted)
        .check_on(&waiting());
    // An interruption is no death: nothing need assert it.
    stopped().check_on(&waiting());
}

#[test]
fn an_interrupted_run_is_not_one_that_died() {
    let failed = stopped()
        .saga(Waiting, "d-1", SagaExpected::Died)
        .outcome_on(&waiting())
        .expect_err("the run was interrupted, not killed");
    assert_eq!(failed.reason(), "Saga: Waiting\n  expected Died\n  actual   Interrupted");
}

#[test]
fn a_run_interrupted_while_its_call_waits_stops_waiting_for_the_answer() {
    Story::new()
        .when(Open { id: "d-1".into() })
        .then(&d1(), [DoorEvent::Opened])
        .call(|check: &Check| check.id == "d-1")
        .when(Stop { id: "d-1".into() })
        .then(&d1(), [DoorEvent::Stopped])
        // No step can answer the call now, and the story does not wait for one.
        .saga(Asking, "d-1", SagaStatus::Interrupted)
        .check_on(&doors(Asking, Model::builder("Gates")).stub::<Check>());
}

#[test]
fn a_saga_waiting_for_an_interrupted_run_is_interrupted_with_it() {
    let host = Host::builder(story_model()).build().unwrap();
    host.start(Outer, "o-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    host.interrupt(Waiting, "o-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(Waiting, "o-1"), Ok(SagaStatus::Interrupted));
    assert_eq!(host.status(Outer, "o-1"), Ok(SagaStatus::Interrupted));
    assert_eq!(host.deaths(), []);
}

fn story_model() -> Model {
    Model::builder("Nested").saga(Outer, |_| Outer).saga(Waiting, |_| Waiting).build().unwrap()
}

#[test]
fn a_policy_waiting_for_an_interrupted_run_fails_interrupted() {
    let failed = Story::new()
        .when(Open { id: "d-1".into() })
        .then(&d1(), [DoorEvent::Opened])
        .when(Stop { id: "d-1".into() })
        .then(&d1(), [DoorEvent::Stopped])
        .outcome_on(&doors(Waiting, Model::builder("Waiters").policy(|_| Awaiting)))
        .expect_err("the waiting policy was interrupted");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Awaiting ← Opened (Door/d-1#1) was interrupted"
    );
}

#[test]
fn a_host_interrupts_a_run_and_its_result_says_so() {
    let host = Host::builder(story_model()).build().unwrap();
    host.start(Waiting, "w-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(Waiting, "w-1"), Ok(SagaStatus::Running));
    host.interrupt(Waiting, "w-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(Waiting, "w-1"), Ok(SagaStatus::Interrupted));
    assert_eq!(block_on(host.result(Waiting, "w-1")), Err(SagaError::Interrupted));
    assert_eq!(host.deaths(), []);
}

#[test]
fn interrupting_a_run_not_started_or_ended_leaves_it_as_it_is() {
    let host = Host::builder(story_model()).build().unwrap();
    host.interrupt(Waiting, "w-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(Waiting, "w-1"), Ok(SagaStatus::NotStarted));
    host.start(Waiting, "w-1", ()).unwrap();
    host.signal(Waiting, "w-1", Go, "now".into()).unwrap();
    block_on(host.settle()).unwrap();
    host.interrupt(Waiting, "w-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(Waiting, "w-1"), Ok(SagaStatus::Completed("now".into())));
}
