//! Calls to external systems: a real call (through an adapter) is recorded
//! and asserted, beside stubbed ones; several are awaited at once, or raced;
//! one with neither a stub nor an adapter fails the policy that made it.

use super::{Bounced, Onboard, SendEmail, Sent, Trial, TrialEvent, start, started, trial_started};
use alchemy_domain_test::effects::{all, join, race};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::saga::SagaExpected;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

#[derive(Default)]
pub struct Welcome;

impl Policy for Welcome {
    const NAME: &'static str = "Welcome";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for Welcome {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::TrialStarted { email } = trigger.event {
            let _ = cx.call(SendEmail { to: email }).await;
        }
    }
}

// A real call, through an adapter that answers from another thread.

struct Later<T>(Arc<Mutex<(Option<T>, Option<Waker>)>>);

impl<T> Future for Later<T> {
    type Output = T;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut slot = self.0.lock().unwrap();
        if let Some(value) = slot.0.take() {
            Poll::Ready(value)
        } else {
            slot.1 = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

fn later<T: Send + 'static>(value: T) -> Later<T> {
    let slot = Arc::new(Mutex::new((None, None::<Waker>)));
    let theirs = slot.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        let mut slot = theirs.lock().unwrap();
        slot.0 = Some(value);
        if let Some(waker) = slot.1.take() {
            waker.wake();
        }
    });
    Later(slot)
}

fn mailing(outbox: Rc<RefCell<Vec<String>>>) -> Story {
    Story::new(
        Model::builder("Mailing")
            .aggregate::<Trial>()
            .policy::<Welcome>()
            .build()
            .unwrap(),
    )
    .adapter(move |email: SendEmail| {
        let outbox = outbox.clone();
        async move {
            if email.to.starts_with("bounce") {
                return Err(Bounced);
            }
            let id = later(format!("m-{}", email.to.len())).await;
            outbox.borrow_mut().push(email.to);
            Ok(Sent { id })
        }
    })
}

#[test]
fn a_real_call_is_recorded_and_asserted() {
    let outbox = Rc::new(RefCell::new(Vec::new()));
    let story = mailing(outbox.clone());
    story
        .scenario()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .call(|email: &SendEmail| email.to == "t-1@example.com")
        .returned::<SendEmail>(Sent { id: "m-15".into() })
        .when(start("bounce"))
        .then(&Trial::at("bounce"), [trial_started("bounce")])
        .call::<SendEmail>(|_| true)
        .failed::<SendEmail>(Bounced)
        .check();
    assert_eq!(*outbox.borrow(), ["t-1@example.com"]);

    let failed = story
        .scenario()
        .when(start("t-2"))
        .then(&Trial::at("t-2"), [trial_started("t-2")])
        .outcome()
        .expect_err("the call is not asserted");
    assert_eq!(
        failed.reason(),
        "real external system calls no step asserts (use returned, failed or died): [Mailer.send(SendEmail { to: \"t-2@example.com\" })]"
    );

    let failed = story
        .scenario()
        .when(start("t-3"))
        .then(&Trial::at("t-3"), [trial_started("t-3")])
        .call::<SendEmail>(|_| true)
        .returned::<SendEmail>(Sent { id: "m-0".into() })
        .outcome()
        .expect_err("another id");
    assert_eq!(
        failed.reason(),
        "Returned: Mailer.send(SendEmail { to: \"t-3@example.com\" })\n  expected Ok(Sent { id: \"m-0\" })\n  actual   Ok(Sent { id: \"m-15\" })"
    );
}

#[test]
fn a_real_call_that_dies_kills_its_run_and_is_asserted() {
    let story = Story::new(
        Model::builder("Onboarding")
            .aggregate::<Trial>()
            .saga::<Onboard>()
            .build()
            .unwrap(),
    )
    .adapter_exit(|email: SendEmail| async move {
        if email.to.starts_with("down") {
            Exit::Die("socket closed".into())
        } else {
            Exit::Success(Sent { id: "m-1".into() })
        }
    });
    story
        .scenario()
        .start::<Onboard>("o-1", "down@example.com".to_string())
        .call::<SendEmail>(|_| true)
        .died::<SendEmail>()
        .saga::<Onboard>("o-1", SagaExpected::Died)
        .check();
    let failed = story
        .scenario()
        .start::<Onboard>("o-1", "up@example.com".to_string())
        .call::<SendEmail>(|_| true)
        .died::<SendEmail>()
        .outcome()
        .expect_err("it returned");
    assert_eq!(
        failed.reason(),
        "Returned: Mailer.send(SendEmail { to: \"up@example.com\" })\n  expected Died\n  actual   Ok(Sent { id: \"m-1\" })"
    );
}

// Effects waited on at once.

/// Welcomes a trial and tells sales, both at once.
#[derive(Default)]
pub struct WelcomeAndTell;

impl Policy for WelcomeAndTell {
    const NAME: &'static str = "WelcomeAndTell";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for WelcomeAndTell {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::TrialStarted { email } = trigger.event {
            let emails = [email, "sales@example.com".to_string()];
            let _ = all(emails.map(|to| cx.call(SendEmail { to }))).await;
        }
    }
}

fn welcoming() -> Story {
    Story::new(
        Model::builder("Welcoming")
            .aggregate::<Trial>()
            .policy::<WelcomeAndTell>()
            .build()
            .unwrap(),
    )
    .stub::<SendEmail>()
}

#[test]
fn a_policy_waits_on_several_calls_at_once() {
    let calls = || {
        welcoming()
            .scenario()
            .when(start("t-1"))
            .then(&Trial::at("t-1"), [trial_started("t-1")])
            .call_as("trial", |email: &SendEmail| email.to == "t-1@example.com")
            .call_as("sales", |email: &SendEmail| email.to == "sales@example.com")
    };
    calls()
        .succeed_as::<SendEmail>("sales", Sent { id: "m-2".into() })
        .succeed_as::<SendEmail>("trial", Sent { id: "m-1".into() })
        .check();
    // One branch that dies kills the policy, whatever the other waits on.
    let failed = calls()
        .die_as::<SendEmail>("trial", "socket closed")
        .outcome()
        .expect_err("the policy died");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy WelcomeAndTell ← TrialStarted (Trial/t-1#1) died: socket closed"
    );
}

/// Sends a reminder, and gives up on it after an hour.
#[derive(Default)]
pub struct Remind;

impl Saga for Remind {
    const NAME: &'static str = "Remind";
    type Input = String;
    type Output = String;
    type Rejection = Never;
    async fn run(&self, cx: Effects, _key: String, email: String) -> Result<String, Never> {
        let sent: Pin<Box<dyn Future<Output = String>>> = Box::pin(async {
            cx.call(SendEmail { to: email })
                .await
                .map_or("bounced".to_string(), |sent| sent.id)
        });
        let late: Pin<Box<dyn Future<Output = String>>> = Box::pin(async {
            cx.sleep(Duration::from_hours(1)).await;
            "gave up".to_string()
        });
        Ok(race([sent, late]).await)
    }
}

fn reminding() -> Story {
    Story::new(
        Model::builder("Reminding")
            .aggregate::<Trial>()
            .saga::<Remind>()
            .build()
            .unwrap(),
    )
    .stub::<SendEmail>()
}

#[test]
fn the_first_effect_to_end_wins_a_race() {
    let pending = || {
        reminding()
            .scenario()
            .start::<Remind>("r-1", "sam@example.com".to_string())
            .call(|email: &SendEmail| email.to == "sam@example.com")
    };
    pending()
        .succeed::<SendEmail>(Sent { id: "m-1".into() })
        .saga::<Remind>("r-1", SagaStatus::Completed("m-1".into()))
        .check();
    // The losing call is withdrawn: nothing is left for the story to answer.
    pending()
        .advance(Duration::from_hours(2))
        .saga::<Remind>("r-1", SagaStatus::Completed("gave up".into()))
        .check();
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct CheckSpam {
    pub to: String,
}

impl Operation for CheckSpam {
    const SYSTEM: &'static str = "Spam";
    const NAME: &'static str = "check";
    type Output = bool;
    type Error = Never;
}

/// Sends the welcome for real while a stubbed check runs beside it.
#[derive(Default)]
pub struct WelcomeAndCheck;

impl Policy for WelcomeAndCheck {
    const NAME: &'static str = "WelcomeAndCheck";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Trial>();
    }
}

impl Reacts<Trial> for WelcomeAndCheck {
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::TrialStarted { email } = trigger.event {
            let checked = CheckSpam { to: email.clone() };
            let _ = join(cx.call(SendEmail { to: email }), cx.call(checked)).await;
        }
    }
}

#[test]
fn a_real_call_beside_a_stubbed_one_ends_before_the_story_goes_on() {
    Story::new(
        Model::builder("Checking")
            .aggregate::<Trial>()
            .policy::<WelcomeAndCheck>()
            .build()
            .unwrap(),
    )
    .stub::<CheckSpam>()
    .adapter(|_: SendEmail| async {
        Ok(Sent {
            id: later("m-1".to_string()).await,
        })
    })
    .scenario()
    .when(start("t-1"))
    .then(&Trial::at("t-1"), [trial_started("t-1")])
    .call(|check: &CheckSpam| check.to == "t-1@example.com")
    // The real call ended while the stubbed one still waits.
    .call::<SendEmail>(|_| true)
    .returned::<SendEmail>(Sent { id: "m-1".into() })
    .succeed::<CheckSpam>(false)
    .check();
}

#[test]
fn an_operation_with_no_stub_and_no_adapter_fails_the_policy() {
    let story = Story::new(
        Model::builder("Mailing")
            .aggregate::<Trial>()
            .policy::<Welcome>()
            .build()
            .unwrap(),
    );
    let failed = story
        .scenario()
        .when(start("t-1"))
        .then(&Trial::at("t-1"), [trial_started("t-1")])
        .outcome()
        .expect_err("nothing answers the call");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Welcome ← TrialStarted (Trial/t-1#1) died: Mailer.send is called, and the story neither stubs it nor has an adapter for it"
    );
}
