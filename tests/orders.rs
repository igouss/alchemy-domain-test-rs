//! Concurrent work, real calls, scheduled commands and defects.

use alchemy_domain_test::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

// A trial that two policies react to at once, both writing one registry.

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TrialEvent {
    TrialStarted { email: String },
    TrialConverted,
    TrialExpired,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum TrialState {
    #[default]
    None,
    Running,
    Converted,
    Expired,
}

pub struct Trial;
impl Aggregate for Trial {
    const NAME: &'static str = "Trial";
    type State = TrialState;
    type Event = TrialEvent;
    fn evolve(_: TrialState, event: &TrialEvent) -> TrialState {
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StartTrial {
    pub id: String,
    pub email: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConvertTrial {
    pub id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExpireTrial {
    pub id: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotRunning;

impl Command for StartTrial {
    type Aggregate = Trial;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        self.id.clone()
    }
}
impl Handles<StartTrial> for Trial {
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
    type Aggregate = Trial;
    type Rejection = NotRunning;
    type Reply = ();
    fn target(&self) -> String {
        self.id.clone()
    }
}
impl Handles<ConvertTrial> for Trial {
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
    type Aggregate = Trial;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        self.id.clone()
    }
}

// Set by a test to plant a bug: an expiry that also ends a converted trial.
thread_local! {
    static EXPIRY_IGNORES_CONVERSION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Handles<ExpireTrial> for Trial {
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RegistryEvent {
    Recorded { trial: String },
    Admitted { trial: String },
}

pub struct Registry;
impl Aggregate for Registry {
    const NAME: &'static str = "Registry";
    type State = Vec<String>;
    type Event = RegistryEvent;
    fn evolve(mut state: Vec<String>, event: &RegistryEvent) -> Vec<String> {
        state.push(match event {
            RegistryEvent::Recorded { trial } => format!("recorded {trial}"),
            RegistryEvent::Admitted { trial } => format!("admitted {trial}"),
        });
        state
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Write {
    pub event: RegistryEvent,
}
impl Command for Write {
    type Aggregate = Registry;
    type Rejection = Never;
    type Reply = ();
    fn target(&self) -> String {
        "all".into()
    }
}
impl Handles<Write> for Registry {
    fn decide(_: &Vec<String>, command: &Write, _: &Cx<'_>) -> Result<Vec<RegistryEvent>, Never> {
        Ok(vec![command.event.clone()])
    }
    fn reply(_: &Vec<String>, _: &Write) {}
}

fn started(event: &TrialEvent) -> bool {
    matches!(event, TrialEvent::TrialStarted { .. })
}

pub struct Recording;
impl Policy for Recording {
    const NAME: &'static str = "Recording";
    type Source = Trial;
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        let _ = cx
            .send(Write {
                event: RegistryEvent::Recorded {
                    trial: trigger.source.id().into(),
                },
            })
            .await;
    }
}

pub struct Admission;
impl Policy for Admission {
    const NAME: &'static str = "Admission";
    type Source = Trial;
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        let _ = cx
            .send(Write {
                event: RegistryEvent::Admitted {
                    trial: trigger.source.id().into(),
                },
            })
            .await;
    }
}

/// Whenever a trial starts, it expires in 14 days unless it converts.
pub struct Expiry;
impl Policy for Expiry {
    const NAME: &'static str = "Expiry";
    type Source = Trial;
    // It awaits nothing, so it returns a future that is already ready.
    fn react(&self, cx: Effects, trigger: Trigger<Trial>) -> impl Future<Output = ()> {
        match trigger.event {
            TrialEvent::TrialStarted { .. } => cx.schedule_in(
                Duration::from_hours(336),
                ExpireTrial {
                    id: trigger.source.id().into(),
                },
            ),
            TrialEvent::TrialConverted if !EXPIRY_IGNORES_CONVERSION.with(std::cell::Cell::get) => {
                let _ = cx.unschedule::<ExpireTrial>(&trigger.source);
            }
            _ => {}
        }
        std::future::ready(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SendEmail {
    pub to: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    pub id: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounced;
impl Operation for SendEmail {
    const SYSTEM: &'static str = "Mailer";
    const NAME: &'static str = "send";
    type Output = Sent;
    type Error = Bounced;
}

pub struct Welcome;
impl Policy for Welcome {
    const NAME: &'static str = "Welcome";
    type Source = Trial;
    fn reacts_to(event: &TrialEvent) -> bool {
        started(event)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Trial>) {
        if let TrialEvent::TrialStarted { email } = trigger.event {
            let _ = cx.call(SendEmail { to: email }).await;
        }
    }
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

fn writers() -> Story {
    Story::new(
        Model::new("Writers")
            .aggregate::<Trial>()
            .aggregate::<Registry>()
            .policy(Recording)
            .policy(Admission)
            .build()
            .unwrap(),
    )
}

#[test]
fn events_two_policies_write_have_no_order() {
    let (t1, all) = (Trial::at("t-1"), Registry::at("all"));
    writers()
        .scenario()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .then(
            &all,
            [any_order([
                RegistryEvent::Recorded {
                    trial: "t-1".into(),
                },
                RegistryEvent::Admitted {
                    trial: "t-1".into(),
                },
            ])],
        )
        .check();
}

#[test]
fn an_ordered_then_fails_in_the_order_it_does_not_hold() {
    let (t1, all) = (Trial::at("t-1"), Registry::at("all"));
    let failed = writers()
        .scenario()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .then(
            &all,
            [
                RegistryEvent::Recorded {
                    trial: "t-1".into(),
                },
                RegistryEvent::Admitted {
                    trial: "t-1".into(),
                },
            ],
        )
        .outcome()
        .expect_err("one order breaks it");
    assert_eq!(
        failed.order,
        [
            "policy Admission ← TrialStarted (Trial/t-1#1) → Write ran before policy Recording ← TrialStarted (Trial/t-1#1) → Write"
        ]
    );
    assert!(failed.reason.contains("The same events, in another order. 2 different commands wrote them in step 1; if the model does not order them, wrap them in any_order(...)"), "{failed}");
    assert!(
        failed
            .reason
            .contains("in another order of concurrent work: policy Admission"),
        "{failed}"
    );
}

#[test]
fn groups_nest() {
    let all = Registry::at("all");
    let (r, a) = (
        |n: &str| RegistryEvent::Recorded { trial: n.into() },
        |n: &str| RegistryEvent::Admitted { trial: n.into() },
    );
    let history = [r("1"), a("2"), r("2"), a("1"), r("3")];
    let story = || {
        writers()
            .scenario()
            .when(Write { event: r("1") })
            .when(Write { event: a("2") })
            .when(Write { event: r("2") })
            .when(Write { event: a("1") })
            .when(Write { event: r("3") })
    };
    story().then(&all, history.clone()).check();
    story()
        .then(
            &all,
            [
                any_order([in_order([r("1"), r("2")]), in_order([a("2"), a("1")])]),
                r("3").into(),
            ],
        )
        .check();
    let failed = story()
        .then(
            &all,
            [
                any_order([in_order([r("2"), r("1")]), in_order([a("2"), a("1")])]),
                r("3").into(),
            ],
        )
        .outcome()
        .expect_err("r2 is not before r1");
    assert!(
        failed.message.contains(
            "expected any(in(Recorded { trial: \"2\" }, Recorded { trial: \"1\" }), in(Admitted"
        ),
        "{failed}"
    );
    let failed = story()
        .then(&all, [r("1"), a("2")])
        .outcome()
        .expect_err("three more events");
    assert!(failed.reason.starts_with("committed events no step asserts (assert them with then): Registry/all: Recorded { trial: \"2\" }, Admitted { trial: \"1\" }, Recorded { trial: \"3\" } (from step 3)"), "{failed}");
}

fn trials() -> Model {
    Model::new("Trials")
        .aggregate::<Trial>()
        .policy(Expiry)
        .build()
        .unwrap()
}

#[test]
fn a_trial_expires_after_fourteen_days() {
    let t1 = Trial::at("t-1");
    Story::new(trials())
        .scenario()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .advance(Duration::from_hours(312))
        .then_nothing(&t1)
        .advance(Duration::from_hours(24))
        .then(&t1, [TrialEvent::TrialExpired])
        .when(ConvertTrial { id: "t-1".into() })
        .rejected(NotRunning)
        .check();
}

#[test]
fn a_converted_trial_never_expires() {
    let t1 = Trial::at("t-1");
    Story::new(trials())
        .scenario()
        .when(start("t-1"))
        .when(ConvertTrial { id: "t-1".into() })
        .then(&t1, [trial_started("t-1"), TrialEvent::TrialConverted])
        .clock("2026-03-01T00:00:00Z")
        .then_nothing(&t1)
        .check();
}

#[test]
fn verify_finds_the_sequence_that_breaks_a_rule() {
    let story = Story::new(trials());
    let verify = || {
        Verify::new(&story)
            .commands([act(start("t-1")), act(ConvertTrial { id: "t-1".into() })])
            .walks(20, 6)
    };
    let report = verify().run().expect("the rule holds");
    assert_eq!(report.rules.len(), 1);
    assert_eq!(report.rules[0].standing, Standing::Checked);

    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(true));
    let not = verify().run().expect_err("the planted bug is found");
    EXPIRY_IGNORES_CONVERSION.with(|flag| flag.set(false));
    assert_eq!(
        not.report.story,
        [
            ".when(StartTrial { id: \"t-1\", email: \"t-1@example.com\" })",
            ".when(ConvertTrial { id: \"t-1\" })",
            ".clock(\"2026-01-15T00:00:00.000Z\")",
        ]
    );
    assert!(not.message.starts_with("Trial.AConvertedTrialNeverExpires (transition) is broken: Trial/t-1 went from \"Converted\" to \"Expired\""), "{not}");
    assert_eq!(not.report.rules[0].standing, Standing::Broken);
}

#[test]
fn verify_says_what_it_did_not_look_at() {
    let story = Story::new(trials());
    let not = Verify::new(&story).run().expect_err("no commands");
    assert!(not.message.starts_with("no commands were given"), "{not}");
    let not = Verify::new(&story)
        .commands([act(ConvertTrial { id: "t-1".into() })])
        .run()
        .expect_err("nothing commits");
    assert!(
        not.message
            .starts_with("Trial.AConvertedTrialNeverExpires (transition) was never looked at"),
        "{not}"
    );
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
        Model::new("Mailing")
            .aggregate::<Trial>()
            .policy(Welcome)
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
        .call::<SendEmail>(json!({ "to": "t-1@example.com" }))
        .returned::<SendEmail>(Sent { id: "m-15".into() })
        .when(start("bounce"))
        .then(&Trial::at("bounce"), [trial_started("bounce")])
        .call::<SendEmail>(json!({}))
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
        failed.reason,
        "real external system calls no step asserts (use call, then returned or failed): [\"Mailer.send({\\\"to\\\":\\\"t-2@example.com\\\"})\"]"
    );

    let failed = story
        .scenario()
        .when(start("t-3"))
        .then(&Trial::at("t-3"), [trial_started("t-3")])
        .call::<SendEmail>(json!({}))
        .returned::<SendEmail>(Sent { id: "m-0".into() })
        .outcome()
        .expect_err("another id");
    assert!(failed.reason.contains("expected {\"_tag\":\"Success\",\"value\":{\"id\":\"m-0\"}}\n  actual   {\"_tag\":\"Success\",\"value\":{\"id\":\"m-15\"}}"), "{failed}");
}

#[test]
fn an_operation_with_no_stub_and_no_adapter_fails_the_policy() {
    let story = Story::new(
        Model::new("Mailing")
            .aggregate::<Trial>()
            .policy(Welcome)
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
        failed.reason,
        "a policy failed: policy Welcome ← TrialStarted (Trial/t-1#1) died: Mailer.send is called, and the story neither stubs it nor has an adapter for it"
    );
}

// A saga that dies.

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

#[test]
fn a_saga_that_dies_must_be_asserted() {
    let story = Story::new(
        Model::new("Onboarding")
            .aggregate::<Trial>()
            .saga(Onboard)
            .build()
            .unwrap(),
    )
    .stub::<SendEmail>();
    let died = || {
        story
            .scenario()
            .start::<Onboard>("o-1", "sam@example.com".to_string())
            .call::<SendEmail>(json!({ "to": "sam@example.com" }))
            .die::<SendEmail>("socket closed")
    };
    let failed = died().outcome().expect_err("the death is not asserted");
    assert_eq!(
        failed.reason,
        "saga Onboard run o-1 died with socket closed, which no step asserts"
    );
    died().saga::<Onboard>("o-1", SagaStatus::Died).check();

    story
        .scenario()
        .start::<Onboard>("o-2", "sam@example.com".to_string())
        .saga::<Onboard>("o-2", SagaStatus::Running)
        .call::<SendEmail>(json!({}))
        .succeed::<SendEmail>(Sent { id: "m-1".into() })
        .saga::<Onboard>("o-2", SagaStatus::Completed("m-1".to_string()))
        .check();
}
