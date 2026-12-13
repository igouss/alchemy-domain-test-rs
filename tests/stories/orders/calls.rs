//! Calls to external systems: a real call that dies or ends beside a stubbed one, several
//! awaited at once or raced; one with neither stub nor adapter fails its policy.

use super::{Onboard, SendEmail, Sent, Trial, TrialEvent, start, started, trial_started};
use crate::later::later;
use alchemy_domain_test::effects::{all, join, race};
use alchemy_domain_test::saga::{Executes, Operation, Saga, SagaExpected, SagaStatus};
use alchemy_domain_test::{
    Aggregate, Effects, Exit, InMemory, Message, Model, Policy, Reacts, Story, Trigger, story,
};
use std::convert::Infallible;
use std::pin::Pin;
use std::time::Duration;

#[derive(Policy)]
#[policy(sources(Trial))]
pub(super) struct Welcome;

impl Reacts<Trial> for Welcome {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::Started { email } = trigger.event {
            let _ = cx.call(SendEmail { to: email }).await;
        }
    }
}

#[test]
#[story]
fn a_real_call_that_dies_kills_its_run_and_is_asserted() {
    let model = InMemory::new(
        Model::builder("Onboarding").aggregate(Trial).saga(Onboard, |_| Onboard).build().unwrap(),
    )
    .adapter_exit(|email: SendEmail| async move {
        if email.to.starts_with("down") {
            Exit::Die("socket closed")
        } else {
            Exit::Success(Sent { id: "m-1" })
        }
    });
    Story::new()
        .start(Onboard, "o-1", "down@example.com".to_string())
        .call(SendEmail { to: "down@example.com" })
        .died::<SendEmail>()
        .saga(Onboard, "o-1", SagaExpected::Died)
        .check_on(&model);
    let failed = Story::new()
        .start(Onboard, "o-1", "up@example.com".to_string())
        .call(SendEmail { to: "up@example.com" })
        .died::<SendEmail>()
        .outcome_on(&model)
        .expect_err("it returned");
    assert_eq!(
        failed.reason(),
        "Returned: Mailer.send(SendEmail { to: \"up@example.com\" })\n  expected Died\n  actual   Ok(Sent { id: \"m-1\" })"
    );
}

/// Welcomes a trial and tells sales, both at once.
#[derive(Policy)]
#[policy(sources(Trial))]
pub(super) struct WelcomeAndTell;

impl Reacts<Trial> for WelcomeAndTell {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::Started { email } = trigger.event {
            let emails = [email, "sales@example.com".to_string()];
            let _ = all(emails.map(|to| cx.call(SendEmail { to }))).await;
        }
    }
}

fn welcoming() -> InMemory {
    InMemory::new(
        Model::builder("Welcoming").aggregate(Trial).policy(|_| WelcomeAndTell).build().unwrap(),
    )
    .stub::<SendEmail>()
}

/// Upstream: Story.test.ts "a policy waits on several calls at once"
#[test]
#[story]
fn a_policy_waits_on_several_calls_at_once() {
    let calls = || {
        Story::new()
            .when(start("t-1"))
            .then(&Trial::at("t-1"), [trial_started("t-1")])
            .call_as("trial", SendEmail { to: "t-1@example.com" })
            .call_as("sales", SendEmail { to: "sales@example.com" })
    };
    calls()
        .succeed_as::<SendEmail>("sales", Sent { id: "m-2" })
        .succeed_as::<SendEmail>("trial", Sent { id: "m-1" })
        .check_on(&welcoming());
    // One branch that dies kills the policy, whatever the other waits on.
    let failed = calls()
        .die_as::<SendEmail>("trial", "socket closed")
        .outcome_on(&welcoming())
        .expect_err("the policy died");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy WelcomeAndTell ← TrialStarted (Trial/t-1#1) died: socket closed"
    );
}

/// Sends a reminder, and gives up on it after an hour.
#[derive(Saga)]
#[saga(input = String, output = String)]
pub(super) struct Remind;

impl Executes<Remind> for Remind {
    async fn run(&self, cx: Effects, _key: String, email: String) -> Result<String, Infallible> {
        let sent: Pin<Box<dyn Future<Output = String>>> = Box::pin(async {
            cx.call(SendEmail { to: email }).await.map_or("bounced".to_string(), |sent| sent.id)
        });
        let late: Pin<Box<dyn Future<Output = String>>> = Box::pin(async {
            cx.sleep(Duration::from_hours(1)).await;
            "gave up".to_string()
        });
        Ok(race([sent, late]).await)
    }
}

fn reminding() -> InMemory {
    InMemory::new(
        Model::builder("Reminding").aggregate(Trial).saga(Remind, |_| Remind).build().unwrap(),
    )
    .stub::<SendEmail>()
}

#[test]
#[story]
fn the_first_effect_to_end_wins_a_race() {
    let pending = || {
        Story::new()
            .start(Remind, "r-1", "sam@example.com".to_string())
            .call(SendEmail { to: "sam@example.com" })
    };
    pending()
        .succeed::<SendEmail>(Sent { id: "m-1" })
        .saga(Remind, "r-1", SagaStatus::Completed("m-1"))
        .check_on(&reminding());
    // The losing call is withdrawn: nothing is left for the story to answer.
    pending()
        .advance(Duration::from_hours(2))
        .saga(Remind, "r-1", SagaStatus::Completed("gave up"))
        .check_on(&reminding());
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct CheckSpam {
    pub to: String,
}

impl Operation for CheckSpam {
    const SYSTEM: &'static str = "Spam";
    const NAME: &'static str = "check";
    type Output = bool;
    type Error = Infallible;
}

/// Sends the welcome for real while a stubbed check runs beside it.
#[derive(Policy)]
#[policy(sources(Trial))]
pub(super) struct WelcomeAndCheck;

impl Reacts<Trial> for WelcomeAndCheck {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::Started { email } = trigger.event {
            let checked = CheckSpam { to: email.clone() };
            let _ = join(cx.call(SendEmail { to: email }), cx.call(checked)).await;
        }
    }
}

#[test]
#[story]
fn a_real_call_beside_a_stubbed_one_ends_before_the_story_goes_on() {
    Story::new()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .call(CheckSpam { to: "t-1@example.com" })
        // The real call ended while the stubbed one still waits.
        .call(SendEmail { to: "t-1@example.com" })
        .returned::<SendEmail>(Sent { id: "m-1" })
        .succeed::<CheckSpam>(false)
        .check_on(
            &InMemory::new(
                Model::builder("Checking")
                    .aggregate(Trial)
                    .policy(|_| WelcomeAndCheck)
                    .build()
                    .unwrap(),
            )
            .stub::<CheckSpam>()
            .adapter(|_: SendEmail| async { Ok(Sent { id: later("m-1".to_string()).await }) }),
        );
}

#[test]
#[story]
fn an_operation_with_no_stub_and_no_adapter_fails_the_policy() {
    let model = InMemory::new(
        Model::builder("Mailing").aggregate(Trial).policy(|_| Welcome).build().unwrap(),
    );
    let failed = Story::new()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .outcome_on(&model)
        .expect_err("nothing answers the call");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Welcome ← TrialStarted (Trial/t-1#1) died: Mailer.send is called, and the story neither stubs it nor has an adapter for it"
    );
}

/// Sends a reminder for real, but goes on without waiting for it.
#[derive(Saga)]
#[saga(input = String, output = String)]
pub(super) struct Hurry;

impl Executes<Hurry> for Hurry {
    async fn run(&self, cx: Effects, _key: String, email: String) -> Result<String, Infallible> {
        let sent: Pin<Box<dyn Future<Output = String>>> = Box::pin(async {
            cx.call(SendEmail { to: email }).await.map_or("bounced".to_string(), |sent| sent.id)
        });
        let now: Pin<Box<dyn Future<Output = String>>> = Box::pin(async { "hurried".to_string() });
        Ok(race([sent, now]).await)
    }
}

#[test]
#[story]
fn a_real_call_a_lost_race_waited_on_stays_unended() {
    let hurrying = InMemory::new(
        Model::builder("Hurrying").aggregate(Trial).saga(Hurry, |_| Hurry).build().unwrap(),
    )
    .adapter(|_: SendEmail| async { Ok(Sent { id: later("m-1".to_string()).await }) });
    let hurried = || {
        Story::new().start(Hurry, "h-1", "sam@example.com".to_string()).saga(
            Hurry,
            "h-1",
            SagaStatus::Completed("hurried"),
        )
    };
    let unasserted = hurried().outcome_on(&hurrying).expect_err("the dropped call is unasserted");
    assert_eq!(
        unasserted.reason(),
        "real external system calls no step asserts (use returned, failed or died): [Mailer.send(SendEmail { to: \"sam@example.com\" })]"
    );
    let unended = hurried()
        .call(SendEmail { to: "sam@example.com" })
        .returned::<SendEmail>(Sent { id: "m-1" })
        .outcome_on(&hurrying)
        .expect_err("the dropped call never ended");
    assert_eq!(
        unended.reason(),
        "Returned: Mailer.send(SendEmail { to: \"sam@example.com\" }) has not ended"
    );
}
