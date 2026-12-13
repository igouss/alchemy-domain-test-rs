//! Services a policy provides around a send reach the command's `decide` when it declares them;
//! the story's own do not, as a policy runs in no request of the story's. A saga run is given
//! nothing of what starts it, a story, a policy, a saga or a host, and gives what it sends itself.

use crate::snapshot::assert_snapshot;
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Handles, InMemory, Message, Model,
    Policy, Reacts, Story, Trigger, Verify, act, rule, story,
};
use bank_domain::CurrentActor;
use std::convert::Infallible;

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
    fn decide(_: &bool, _: &Knock, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Infallible> {
        Ok(vec![DoorEvent::Knocked])
    }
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
    async fn run(&self, cx: Effects, door: String, (): ()) -> Result<(), Infallible> {
        let _ = cx.send(Open { door }).await;
        Ok(())
    }
}

/// How a run of `Doorman` dies: the `Open` it sends goes without an actor.
const DOORMAN_DIED: &str = "saga Doorman run front died with Open needs the request context CurrentActor, and was sent without it, which no step asserts";

/// A saga run is given nothing the story that starts it carries, as upstream's run is drained
/// outside what the story provides: `Doorman` sends `Open` without the story's actor, and dies.
#[test]
#[story]
fn a_saga_run_is_given_nothing_the_story_that_starts_it_carries() {
    let model = Model::builder("House").aggregate(Door).saga(Doorman, |_| Doorman).build();
    let failed = Story::new()
        .provide(CurrentActor::System("bank"))
        .start(Doorman, "front", ())
        .outcome_on(&InMemory::new(model.expect("the house is well defined")))
        .expect_err("Open is sent without an actor");
    assert_eq!(failed.reason(), DOORMAN_DIED);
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
        not.message()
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
        "  ✓ Door.AKnockCarriesNoActor (transition): checked, looked at 12 times\n  2 sequences run, with each event delivered twice, each reaction also run behind the others that wait"
    );
}

/// Starts a doorman when someone knocks, as the system.
#[derive(Clone, Policy)]
#[policy(sources(Door))]
struct Porter;

impl Reacts<Door> for Porter {
    fn reacts_to(event: &DoorEvent) -> bool {
        *event == DoorEvent::Knocked
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let cx = cx.with(CurrentActor::System("Porter".into()));
        cx.start(Doorman, trigger.source.id(), ()).await;
    }
}

/// Starts a doorman for the door it runs for, as the system.
#[derive(Debug, Saga)]
struct Concierge;

impl Executes<Concierge> for Concierge {
    async fn run(&self, cx: Effects, door: String, (): ()) -> Result<(), Infallible> {
        let cx = cx.with(CurrentActor::System("Concierge".into()));
        cx.start(Doorman, door, ()).await;
        Ok(())
    }
}

/// The house, with `Porter`, `Concierge` and `Doorman`.
fn lodge() -> Model {
    Model::builder("Lodge")
        .aggregate(Door)
        .policy(|_| Porter)
        .saga(Concierge, |_| Concierge)
        .saga(Doorman, |_| Doorman)
        .build()
        .expect("the lodge is well defined")
}

/// A saga run is given nothing of the policy or the saga that starts it: each starts `Doorman` as
/// the system, and the `Open` it sends dies without an actor.
#[test]
#[story]
fn a_saga_run_is_given_nothing_the_policy_or_saga_that_starts_it_provides() {
    let failed = Story::new()
        .when(Knock { door: "front" })
        .then(&Door::at("front"), [DoorEvent::Knocked])
        .outcome_on(&InMemory::new(lodge()))
        .expect_err("Open is sent without an actor");
    assert_eq!(failed.reason(), DOORMAN_DIED);
    let failed = Story::new()
        .start(Concierge, "front", ())
        .outcome_on(&InMemory::new(lodge()))
        .expect_err("Open is sent without an actor");
    assert_eq!(failed.reason(), DOORMAN_DIED);
}

/// A saga run a host starts is given none of the host's services: the host provides the system,
/// and the `Open` `Doorman` sends dies without it.
#[test]
#[story]
fn a_saga_run_is_given_none_of_the_services_of_the_host_that_starts_it() {
    let house = Model::builder("House").aggregate(Door).saga(Doorman, |_| Doorman).build();
    let host = Host::builder(house.expect("the house is well defined"))
        .provide(CurrentActor::System("host"))
        .build()
        .expect("the host is built");
    host.start(Doorman, "front", ()).expect("the house runs Doorman");
    block_on(host.settle()).expect("the host settles");
    let died = Defect::new("Open needs the request context CurrentActor, and was sent without it");
    assert_eq!(host.status(Doorman, "front").unwrap(), SagaStatus::Died(died));
}

/// Opens the door it runs for as the system, which it gives the `Open` it sends itself.
#[derive(Debug, Saga)]
struct Doorkeeper;

impl Executes<Doorkeeper> for Doorkeeper {
    async fn run(&self, cx: Effects, door: String, (): ()) -> Result<(), Infallible> {
        let cx = cx.with(CurrentActor::System("Doorkeeper".into()));
        let _ = cx.send(Open { door }).await;
        Ok(())
    }
}

/// A saga run gives the request context a command it sends declares itself, as upstream's handler
/// is given it by its saga's Layer: `Doorkeeper` opens the door as the system, whoever started it.
#[test]
#[story]
fn a_saga_run_gives_the_request_context_its_command_declares_itself() {
    let house = Model::builder("House").aggregate(Door).saga(Doorkeeper, |_| Doorkeeper).build();
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .start(Doorkeeper, "front", ())
        .then(&Door::at("front"), [DoorEvent::Opened])
        .saga(Doorkeeper, "front", SagaStatus::Completed(()))
        .check_on(&InMemory::new(house.expect("the house is well defined")));
}
