//! A saga's external system call waits until the story answers it, or fails with its declared
//! error; a saga that dies reads as `Died` and fails the story unless a step asserts it.

use super::model::*;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::saga::SagaExpected;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct SanctionsDown;

/// Whether a wallet is clear of sanctions.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Check {
    pub wallet: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Checked {
    pub clear: bool,
}

impl Operation for Check {
    const SYSTEM: &'static str = "Sanctions";
    const NAME: &'static str = "check";
    type Output = Checked;
    type Error = SanctionsDown;
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ScreenRefused {
    Flagged,
    ScreeningUnavailable,
}

/// Asks whether a wallet is clear, and refuses it if not.
#[derive(Clone, Copy, Debug)]
pub struct Screen;
impl Saga for Screen {
    const NAME: &'static str = "Screen";
    type Input = String;
    type Output = ();
    type Rejection = ScreenRefused;
}

impl Executes<Screen> for Screen {
    async fn run(&self, cx: Effects, _: String, wallet: String) -> Result<(), ScreenRefused> {
        let checked = cx
            .call(Check { wallet })
            .await
            .map_err(|SanctionsDown| ScreenRefused::ScreeningUnavailable)?;
        if checked.clear { Ok(()) } else { Err(ScreenRefused::Flagged) }
    }
}

/// Dies at its first step.
#[derive(Clone, Copy, Debug)]
pub struct Explode;
impl Saga for Explode {
    const NAME: &'static str = "Explode";
    type Input = ();
    type Output = ();
    type Rejection = Never;
}

impl Executes<Explode> for Explode {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Never> {
        cx.defect("boom").await
    }
}

/// Screens the wallet a transfer debits, or, for a transfer that needs
/// approval, starts the saga that dies.
#[derive(Debug)]
pub struct StartChecks;
impl Policy for StartChecks {
    const NAME: &'static str = "StartChecks";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Transfer>();
    }
}
impl Reacts<Transfer> for StartChecks {
    async fn react(&self, cx: Effects, trigger: Trigger<Transfer>) {
        let id = trigger.source.id();
        if let TransferEvent::Requested { from, approval, .. } = trigger.event {
            if approval {
                drop(cx.start(Explode, id, ()).await);
            } else {
                drop(cx.start(Screen, id, from).await);
            }
        }
    }
}

fn checks() -> InMemory {
    InMemory::new(
        Model::builder("Checks")
            .aggregate(Wallet)
            .aggregate(Transfer)
            .policy(|_| StartChecks)
            .saga(Screen, |_| Screen)
            .saga(Explode, |_| Explode)
            .build()
            .unwrap(),
    )
    .stub::<Check>()
}

/// Upstream: Saga.test.ts "a step's external system call waits until the story answers it"
#[test]
#[story]
fn a_step_s_external_system_call_waits_until_the_story_answers_it() {
    Story::new()
        .when(request(40))
        .then(&t1(), [requested(40)])
        .saga(Screen, "t-1", SagaStatus::Running)
        .call(|check: &Check| check.wallet == "alice")
        .succeed::<Check>(Checked { clear: false })
        .saga(Screen, "t-1", SagaStatus::Rejected(ScreenRefused::Flagged))
        .check_on(&checks());
}

/// Upstream: Saga.test.ts "a step's external system call fails with the operation's declared error"
#[test]
#[story]
fn a_step_s_external_system_call_fails_with_the_operation_s_declared_error() {
    Story::new()
        .when(request(40))
        .then(&t1(), [requested(40)])
        .call(|check: &Check| check.wallet == "alice")
        .fail::<Check>(SanctionsDown)
        .saga(Screen, "t-1", SagaStatus::Rejected(ScreenRefused::ScreeningUnavailable))
        .check_on(&checks());
}

/// Upstream: Saga.test.ts "a step's external system call that dies kills the saga"
#[test]
#[story]
fn a_step_s_external_system_call_that_dies_kills_the_saga() {
    Story::new()
        .when(request(40))
        .then(&t1(), [requested(40)])
        .call_as("t-1", |check: &Check| check.wallet == "alice")
        .die_as::<Check>("t-1", "socket closed")
        .saga(Screen, "t-1", SagaExpected::Died)
        .check_on(&checks());
}

/// Upstream: Saga.test.ts "a saga that dies reads as Died"
#[test]
#[story]
fn a_saga_that_dies_reads_as_died() {
    Story::new()
        .when(request_with_approval(40))
        .then(&t1(), [requested_with_approval(40)])
        .saga(Explode, "t-1", SagaExpected::Died)
        .check_on(&checks());
}

/// Upstream: Saga.test.ts "a saga that dies fails the story unless a step asserts it"
#[test]
#[story]
fn a_saga_that_dies_fails_the_story_unless_a_step_asserts_it() {
    let failed = Story::new()
        .when(request_with_approval(40))
        .outcome_on(&checks())
        .expect_err("the run died");
    assert_eq!(failed.reason(), "saga Explode run t-1 died with boom, which no step asserts");
}
