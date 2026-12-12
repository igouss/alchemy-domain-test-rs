//! Services a policy provides around a send reach the command's `decide` when it declares them;
//! the story's own do not, as a policy runs in no request of the story's. A saga run sends with
//! what it was started with: from a story, what the saga declares of what the story carries.

use crate::snapshot::assert_snapshot;
use alchemy_domain_test::prelude::*;
use bank_domain::CurrentActor;

/// A door anyone may knock at, and only the system may open.
#[derive(Block)]
struct Door;

#[derive(Clone, Debug, PartialEq, Message)]
enum DoorEvent {
    Knocked,
    Opened,
}

impl Aggregate for Door {
    type State = bool;
    type Event = DoorEvent;
    type Commands = (Knock, Open);

    fn evolve(open: bool, event: &DoorEvent, _: &Envelope<'_>) -> bool {
        open || *event == DoorEvent::Opened
    }

    /// `Knock` declares no request context, so its step carries none, whatever it was sent with.
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "AKnockCarriesNoActor",
            rule!(|step| {
                step.command::<Knock>().is_none() || step.get::<CurrentActor>().is_none()
            }),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Knock {
    door: String,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = CurrentActor, rejection = NotTheSystem)]
struct Open {
    door: String,
}

/// Only the system opens a door.
#[derive(Clone, Debug, PartialEq, Message)]
struct NotTheSystem;

impl Handles<Knock> for Door {
    fn target(command: &Knock) -> String {
        command.door.clone()
    }
    fn decide(_: &bool, _: &Knock, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Never> {
        Ok(vec![DoorEvent::Knocked])
    }
    fn reply(_: &bool, _: &Knock) {}
}

impl Handles<Open> for Door {
    fn target(command: &Open) -> String {
        command.door.clone()
    }
    fn decide(
        _: &bool,
        _: &Open,
        cx: &Cx<'_, CurrentActor>,
    ) -> Result<Vec<DoorEvent>, NotTheSystem> {
        if let CurrentActor::System(_) = cx.context() {
            Ok(vec![DoorEvent::Opened])
        } else {
            Err(NotTheSystem)
        }
    }
    fn reply(_: &bool, _: &Open) {}
}

/// Opens the door when someone knocks: as the system, or as whoever knocked.
#[derive(Clone, Policy)]
#[policy(sources(Door))]
struct Butler {
    as_the_system: bool,
}

impl Reacts<Door> for Butler {
    fn reacts_to(event: &DoorEvent) -> bool {
        *event == DoorEvent::Knocked
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let cx =
            if self.as_the_system { cx.with(CurrentActor::System("Butler".into())) } else { cx };
        let open = Open { door: trigger.source.id().to_string() };
        let _ = cx.send(open).await;
    }
}

fn house(as_the_system: bool) -> InMemory {
    InMemory::new(
        Model::builder("House")
            .aggregate(Door)
            .policy(move |_| Butler { as_the_system })
            .build()
            .expect("the house is well defined"),
    )
}

#[test]
#[story]
fn what_a_policy_provides_around_its_send_reaches_decide() {
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(Knock { door: "front" })
        .then(&Door::at("front"), [DoorEvent::Knocked, DoorEvent::Opened])
        .check_on(&house(true));
}

/// A policy runs in no request of the story's: what it sends carries only
/// what it provides, as upstream's command restores the context it was sent
/// with. `Open` needs an actor, and dies without one.
#[test]
#[story]
fn a_policy_that_provides_nothing_sends_without_a_request_context() {
    let failed = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(Knock { door: "front" })
        .then(&Door::at("front"), [DoorEvent::Knocked])
        .outcome_on(&house(false))
        .expect_err("Open is sent without an actor");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Butler ← Knocked (Door/front#1) died: Open needs the request context CurrentActor, and was sent without it"
    );
}

/// Opens the door it runs for, providing no one.
#[derive(Debug, Saga)]
struct Doorman;

impl Executes<Doorman> for Doorman {
    async fn run(&self, cx: Effects, door: String, (): ()) -> Result<(), Never> {
        let _ = cx.send(Open { door }).await;
        Ok(())
    }
}

/// A saga run sends with the services it was started with and those it
/// provides: started with none, it sends `Open` without an actor, which
/// dies, and the run with it.
#[test]
#[story]
fn a_saga_started_with_nothing_sends_without_a_request_context() {
    let model = Model::builder("House").aggregate(Door).saga(Doorman, |_| Doorman).build();
    let failed = Story::new()
        .start(Doorman, "front", ())
        .outcome_on(&InMemory::new(model.expect("the house is well defined")))
        .expect_err("Open is sent without an actor");
    assert_eq!(
        failed.reason(),
        "saga Doorman run front died with Open needs the request context CurrentActor, and was sent without it, which no step asserts"
    );
}

/// `Verify` sends each act with each value it is given of the request
/// context its command declares: given no actor, it refuses `Open` before it
/// runs anything.
#[test]
#[story]
fn verify_refuses_a_command_whose_request_context_it_is_given_no_value_of() {
    let not = Verify::new(&house(true))
        .commands([act(Open { door: "front" })])
        .walks(0, 0)
        .run()
        .expect_err("no actor is given");
    assert_snapshot!(
        "verify_refuses_a_command_whose_request_context_it_is_given_no_value_of",
        not.message
    );
}

/// Knocks at the back door, as the system, once the front one opens.
#[derive(Clone, Policy)]
#[policy(sources(Door))]
struct Echo;

impl Reacts<Door> for Echo {
    fn reacts_to(event: &DoorEvent) -> bool {
        *event == DoorEvent::Opened
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        if trigger.source.id() == "front" {
            let cx = cx.with(CurrentActor::System("Echo".into()));
            let _ = cx.send(Knock { door: "back".to_string() }).await;
        }
    }
}

/// What a policy provides around a send of a command that does not declare
/// it reaches neither its `decide` nor its step: `Verify` holds the knock at
/// the back door, which `Echo` sends as the system, to `AKnockCarriesNoActor`.
#[test]
#[story]
fn a_context_a_command_does_not_declare_does_not_reach_its_step() {
    let in_memory = InMemory::new(
        Model::builder("House")
            .aggregate(Door)
            .policy(|_| Butler { as_the_system: true })
            .policy(|_| Echo)
            .build()
            .expect("the house is well defined"),
    );
    let report = Verify::new(&in_memory)
        .commands([act(Knock { door: "front" })])
        .walks(0, 0)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(
        report.to_string(),
        "  ✓ Door.AKnockCarriesNoActor (transition): checked, looked at 12 times\n  2 sequences run"
    );
}

/// A story starts a saga's run with what the saga declares of what the story carries, and nothing
/// else of it, as upstream's run sees none of what a story provides: `Doorman` declares nothing,
/// so the `Open` it sends goes without the actor the story carries, and dies.
#[test]
#[story]
fn a_saga_that_declares_nothing_is_started_with_nothing_the_story_carries() {
    let model = Model::builder("House").aggregate(Door).saga(Doorman, |_| Doorman).build();
    let failed = Story::new()
        .provide(CurrentActor::System("bank"))
        .start(Doorman, "front", ())
        .outcome_on(&InMemory::new(model.expect("the house is well defined")))
        .expect_err("Open is sent without an actor");
    assert_eq!(
        failed.reason(),
        "saga Doorman run front died with Open needs the request context CurrentActor, and was sent without it, which no step asserts"
    );
}

/// Opens the door it runs for, as the actor it is started with.
#[derive(Debug, Saga)]
#[saga(context = CurrentActor)]
struct Doorkeeper;

impl Executes<Doorkeeper> for Doorkeeper {
    async fn run(&self, cx: Effects, door: String, (): ()) -> Result<(), Never> {
        let _ = cx.send(Open { door }).await;
        Ok(())
    }
}

/// Starts a doorkeeper when someone knocks: as the system, or as no one.
#[derive(Clone, Policy)]
#[policy(sources(Door))]
struct Porter {
    as_the_system: bool,
}

impl Reacts<Door> for Porter {
    fn reacts_to(event: &DoorEvent) -> bool {
        *event == DoorEvent::Knocked
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let cx =
            if self.as_the_system { cx.with(CurrentActor::System("Porter".into())) } else { cx };
        cx.start(Doorkeeper, trigger.source.id(), ()).await;
    }
}

fn lodge(as_the_system: bool) -> InMemory {
    InMemory::new(
        Model::builder("Lodge")
            .aggregate(Door)
            .policy(move |_| Porter { as_the_system })
            .saga(Doorkeeper, |_| Doorkeeper)
            .build()
            .expect("the lodge is well defined"),
    )
}

/// A policy starts a saga's run with what it provides, and a run started without a request
/// context its saga declares dies before it runs, as a command sent without one dies before it
/// is decided.
#[test]
#[story]
fn a_saga_started_without_the_context_it_declares_dies_before_it_runs() {
    Story::new()
        .when(Knock { door: "front" })
        .then(&Door::at("front"), [DoorEvent::Knocked, DoorEvent::Opened])
        .saga(Doorkeeper, "front", SagaStatus::Completed(()))
        .check_on(&lodge(true));
    let failed = Story::new()
        .when(Knock { door: "front" })
        .then(&Door::at("front"), [DoorEvent::Knocked])
        .outcome_on(&lodge(false))
        .expect_err("the doorkeeper is started without an actor");
    assert_eq!(
        failed.reason(),
        "saga Doorkeeper run front died with Doorkeeper needs the request context CurrentActor, and was started without it, which no step asserts"
    );
}
