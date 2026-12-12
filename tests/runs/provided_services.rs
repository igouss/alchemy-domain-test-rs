//! Services a policy provides around a send reach the command's `decide` when it declares them;
//! the story's own do not, as a policy runs in no request of the story's.

use alchemy_domain_test::prelude::*;
use bank_domain::CurrentActor;

/// A door anyone may knock at, and only the system may open.
struct Door;

#[derive(Clone, Debug, PartialEq, Message)]
enum DoorEvent {
    Knocked,
    Opened,
}

impl Aggregate for Door {
    const NAME: &'static str = "Door";
    type State = bool;
    type Event = DoorEvent;
    type Commands = (Knock, Open);

    fn evolve(open: bool, event: &DoorEvent, _: &Envelope<'_>) -> bool {
        open || *event == DoorEvent::Opened
    }

    /// `Knock` declares no request context, so its step carries none, whatever it was sent with.
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new("AKnockCarriesNoActor", |step| {
            step.command::<Knock>().is_none() || step.get::<CurrentActor>().is_none()
        })]
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Knock {
    door: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Open {
    door: String,
}

/// Only the system opens a door.
#[derive(Clone, Debug, PartialEq, Message)]
struct NotTheSystem;

impl Command for Knock {
    const NAME: &'static str = "Knock";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Command for Open {
    const NAME: &'static str = "Open";
    type Rejection = NotTheSystem;
    type Reply = ();
    type Context = CurrentActor;
}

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
#[derive(Clone)]
struct Butler {
    as_the_system: bool,
}

impl Policy for Butler {
    const NAME: &'static str = "Butler";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Door>();
    }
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

/// Knocks at the back door, as the system, once the front one opens.
#[derive(Clone)]
struct Echo;

impl Policy for Echo {
    const NAME: &'static str = "Echo";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Door>();
    }
}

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
