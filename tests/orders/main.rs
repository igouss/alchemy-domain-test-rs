//! Concurrent work, real calls, scheduled commands and defects, told about
//! trials: the `Trial` model the topics share is here, and a block only one
//! topic uses is in that topic's file.

mod calls;
mod defects;
mod ordering;
mod scheduling;
mod verifying;

use alchemy_domain_test::effects::Due;
use alchemy_domain_test::prelude::*;
use std::time::Duration;

// A trial that two policies react to at once, both writing one registry.

#[derive(Clone, Debug, PartialEq, Message)]
pub enum TrialEvent {
    TrialStarted { email: String },
    TrialConverted,
    TrialExpired,
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum TrialState {
    #[default]
    None,
    Running,
    Converted,
    Expired,
}

#[derive(Debug)]
pub struct Trial;

impl Aggregate for Trial {
    const NAME: &'static str = "Trial";
    type State = TrialState;
    type Event = TrialEvent;
    type Commands = (StartTrial, ConvertTrial, ExpireTrial);
    fn evolve(_: TrialState, event: &TrialEvent, _: &Envelope<'_>) -> TrialState {
        match event {
            TrialEvent::TrialStarted { .. } => TrialState::Running,
            TrialEvent::TrialConverted => TrialState::Converted,
            TrialEvent::TrialExpired => TrialState::Expired,
        }
    }
    fn transitions() -> Vec<Transition<TrialState>> {
        vec![Transition::new(
            "AConvertedTrialNeverExpires",
            |before, after| *before != TrialState::Converted || *after == TrialState::Converted,
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct StartTrial {
    pub id: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ConvertTrial {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ExpireTrial {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotRunning;

impl Command for StartTrial {
    const NAME: &'static str = "StartTrial";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<StartTrial> for Trial {
    fn target(command: &StartTrial) -> String {
        command.id.clone()
    }
    fn decide(
        state: &TrialState,
        command: &StartTrial,
        _: &Cx<'_>,
    ) -> Result<Vec<TrialEvent>, Never> {
        Ok(if *state == TrialState::None {
            vec![TrialEvent::TrialStarted {
                email: command.email.clone(),
            }]
        } else {
            vec![]
        })
    }
    fn reply(_: &TrialState, _: &StartTrial) {}
}

impl Command for ConvertTrial {
    const NAME: &'static str = "ConvertTrial";
    type Rejection = NotRunning;
    type Reply = ();
}

impl Handles<ConvertTrial> for Trial {
    fn target(command: &ConvertTrial) -> String {
        command.id.clone()
    }
    fn decide(
        state: &TrialState,
        _: &ConvertTrial,
        _: &Cx<'_>,
    ) -> Result<Vec<TrialEvent>, NotRunning> {
        if *state == TrialState::Running {
            Ok(vec![TrialEvent::TrialConverted])
        } else {
            Err(NotRunning)
        }
    }
    fn reply(_: &TrialState, _: &ConvertTrial) {}
}

impl Command for ExpireTrial {
    const NAME: &'static str = "ExpireTrial";
    type Rejection = Never;
    type Reply = ();
}

// Set by a test to plant a bug: an expiry that also ends a converted trial.
thread_local! {
    static EXPIRY_IGNORES_CONVERSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Handles<ExpireTrial> for Trial {
    fn target(command: &ExpireTrial) -> String {
        command.id.clone()
    }
    fn decide(state: &TrialState, _: &ExpireTrial, _: &Cx<'_>) -> Result<Vec<TrialEvent>, Never> {
        let buggy = EXPIRY_IGNORES_CONVERSION.with(std::cell::Cell::get);
        Ok(
            if *state == TrialState::Running || (buggy && *state == TrialState::Converted) {
                vec![TrialEvent::TrialExpired]
            } else {
                vec![]
            },
        )
    }
    fn reply(_: &TrialState, _: &ExpireTrial) {}
}

fn started(event: &TrialEvent) -> bool {
    matches!(event, TrialEvent::TrialStarted { .. })
}

/// Whenever a trial starts, it expires in 14 days unless it converts.
#[derive(Debug, Default)]
pub struct Expiry;

impl Policy for Expiry {
    const NAME: &'static str = "Expiry";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for Expiry {
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        match trigger.event {
            TrialEvent::TrialStarted { .. } => {
                cx.schedule(
                    ExpireTrial {
                        id: trigger.source.id().into(),
                    },
                    Due::after(Duration::from_hours(336)).id("expiry"),
                )
                .await;
            }
            TrialEvent::TrialConverted if !EXPIRY_IGNORES_CONVERSION.with(std::cell::Cell::get) => {
                let _ = cx.unschedule(&trigger.source, "expiry");
            }
            _ => {}
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct SendEmail {
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Sent {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Bounced;

impl Operation for SendEmail {
    const SYSTEM: &'static str = "Mailer";
    const NAME: &'static str = "send";
    type Output = Sent;
    type Error = Bounced;
}

fn start(id: &str) -> StartTrial {
    StartTrial {
        id: id.into(),
        email: format!("{id}@example.com"),
    }
}

fn trial_started(id: &str) -> TrialEvent {
    TrialEvent::TrialStarted {
        email: format!("{id}@example.com"),
    }
}

fn trials() -> Model {
    Model::builder("Trials")
        .aggregate::<Trial>()
        .policy::<Expiry>()
        .build()
        .unwrap()
}

// A saga that dies.

#[derive(Debug, Default)]
pub struct Onboard;

impl Saga for Onboard {
    const NAME: &'static str = "Onboard";
    type Input = String;
    type Output = String;
    type Rejection = Never;
    async fn run(&self, cx: Effects, _key: String, email: String) -> Result<String, Never> {
        let sent = cx.call(SendEmail { to: email }).await;
        Ok(sent.map_or("bounced".to_string(), |sent| sent.id))
    }
}
