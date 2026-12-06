//! Services a policy provides around a send travel with the command to its
//! `decide`, over the story's provided ones (upstream's request context:
//! the `FraudReview` policy sends `FreezeAccount` inside
//! `provideService(CurrentActor, system("FraudReview"))`).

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
}

impl Command for Open {
    const NAME: &'static str = "Open";
    type Rejection = NotTheSystem;
    type Reply = ();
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
    fn decide(_: &bool, _: &Open, cx: &Cx<'_>) -> Result<Vec<DoorEvent>, NotTheSystem> {
        if cx.get::<CurrentActor>() == Some(&CurrentActor::System) {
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
        let cx = if self.as_the_system {
            cx.with(CurrentActor::System)
        } else {
            cx
        };
        let open = Open {
            door: trigger.source.id().to_string(),
        };
        let _ = cx.send(open).await;
    }
}

fn house(as_the_system: bool) -> Story {
    Story::new(
        Model::builder("House")
            .aggregate::<Door>()
            .policy_with(move |_| Butler { as_the_system })
            .build()
            .expect("the house is well defined"),
    )
}

#[test]
fn what_a_policy_provides_around_its_send_reaches_decide() {
    house(true)
        .scenario()
        .provide(CurrentActor::Customer("sam".into()))
        .when(Knock {
            door: "front".into(),
        })
        .then(&Door::at("front"), [DoorEvent::Knocked, DoorEvent::Opened])
        .check();
}

#[test]
fn a_policy_that_provides_nothing_sends_under_the_storys_services() {
    house(false)
        .scenario()
        .provide(CurrentActor::Customer("sam".into()))
        .when(Knock {
            door: "front".into(),
        })
        .then(&Door::at("front"), [DoorEvent::Knocked])
        .check();
}
