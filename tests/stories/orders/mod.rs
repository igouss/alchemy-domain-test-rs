//! Concurrent work, real calls, scheduled commands and defects in stories: the `Trial` model the
//! topics share is here.

mod calls;
mod defects;
mod fan_out;
mod ordering;
mod scheduling;
mod verifying;

use alchemy_domain_test::aggregate::{Ref, Transition};
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::saga::{Executes, Operation, Saga};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, Message, Model, Policy, Reacts,
    Trigger, rule,
};
use std::convert::Infallible;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum TrialEvent {
    #[message(tag = "TrialStarted")]
    Started { email: String },
    #[message(tag = "TrialConverted")]
    Converted,
    #[message(tag = "TrialExpired")]
    Expired,
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) enum TrialState {
    #[default]
    None,
    Running,
    Converted,
    Expired,
}

#[derive(Debug, Block)]
pub(crate) struct Trial;

impl Aggregate for Trial {
    type State = TrialState;
    type Event = TrialEvent;
    type Commands = (StartTrial, ConvertTrial, ExpireTrial);
    fn evolve(_: TrialState, event: &TrialEvent, _: &Envelope<'_>) -> TrialState {
        match event {
            TrialEvent::Started { .. } => TrialState::Running,
            TrialEvent::Converted => TrialState::Converted,
            TrialEvent::Expired => TrialState::Expired,
        }
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "AConvertedTrialNeverExpires",
            rule!(|step| {
                *step.before() != TrialState::Converted || *step.after() == TrialState::Converted
            }),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct StartTrial {
    pub id: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotRunning)]
pub(crate) struct ConvertTrial {
    pub id: String,
}

/// Expires a running or a converted trial: `Expiry` cancels it when a trial converts.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct ExpireTrial {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct NotRunning;

impl Handles<StartTrial> for Trial {
    fn target(command: &StartTrial) -> String {
        command.id.clone()
    }
    fn decide(
        state: &TrialState,
        command: &StartTrial,
        _: &Cx<'_>,
    ) -> Result<Vec<TrialEvent>, Infallible> {
        Ok(if *state == TrialState::None {
            vec![TrialEvent::Started { email: command.email.clone() }]
        } else {
            vec![]
        })
    }
    fn reply(_: &TrialState, _: &StartTrial) {}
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
            Ok(vec![TrialEvent::Converted])
        } else {
            Err(NotRunning)
        }
    }
    fn reply(_: &TrialState, _: &ConvertTrial) {}
}

impl Handles<ExpireTrial> for Trial {
    fn target(command: &ExpireTrial) -> String {
        command.id.clone()
    }
    fn decide(
        state: &TrialState,
        _: &ExpireTrial,
        _: &Cx<'_>,
    ) -> Result<Vec<TrialEvent>, Infallible> {
        Ok(if matches!(state, TrialState::Running | TrialState::Converted) {
            vec![TrialEvent::Expired]
        } else {
            vec![]
        })
    }
    fn reply(_: &TrialState, _: &ExpireTrial) {}
}

fn started(event: &TrialEvent) -> bool {
    matches!(event, TrialEvent::Started { .. })
}

/// Whenever a trial starts, it expires in 14 days unless it converts.
#[derive(Debug, Policy)]
#[policy(sources(Trial))]
pub(crate) struct Expiry;

impl Reacts<Trial> for Expiry {
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        match trigger.event {
            TrialEvent::Started { .. } => schedule_expiry(&cx, &trigger.source).await,
            TrialEvent::Converted => {
                let _ = cx.unschedule(&trigger.source, "expiry");
            }
            TrialEvent::Expired => {}
        }
    }
}

/// The planted bug: a trial expires in 14 days, converted or not.
#[derive(Debug, Policy)]
#[policy(sources(Trial))]
pub(crate) struct ExpiryIgnoringConversion;

impl Reacts<Trial> for ExpiryIgnoringConversion {
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if started(&trigger.event) {
            schedule_expiry(&cx, &trigger.source).await;
        }
    }
}

async fn schedule_expiry(cx: &Effects, trial: &Ref<Trial>) {
    let expire = ExpireTrial { id: trial.id().into() };
    cx.schedule(expire, Due::after(Duration::from_hours(336)).id("expiry")).await;
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct SendEmail {
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Sent {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Bounced;

impl Operation for SendEmail {
    const SYSTEM: &'static str = "Mailer";
    const NAME: &'static str = "send";
    type Output = Sent;
    type Error = Bounced;
}

fn start(id: &str) -> StartTrial {
    StartTrial { id: id.into(), email: format!("{id}@example.com") }
}

fn trial_started(id: &str) -> TrialEvent {
    TrialEvent::Started { email: format!("{id}@example.com") }
}

fn trials() -> Model {
    Model::builder("Trials").aggregate(Trial).policy(|_| Expiry).build().unwrap()
}

fn trials_whose_expiry_ignores_conversion() -> Model {
    Model::builder("Trials").aggregate(Trial).policy(|_| ExpiryIgnoringConversion).build().unwrap()
}

/// Sends a trial's welcome email, and ends with its id, or "bounced".
#[derive(Debug, Saga)]
#[saga(input = String, output = String)]
pub(crate) struct Onboard;

impl Executes<Onboard> for Onboard {
    async fn run(&self, cx: Effects, _key: String, email: String) -> Result<String, Infallible> {
        let sent = cx.call(SendEmail { to: email }).await;
        Ok(sent.map_or("bounced".to_string(), |sent| sent.id))
    }
}
