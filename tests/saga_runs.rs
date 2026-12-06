//! A saga run's handle inside the model: a policy signals a run, reads where
//! it is, and waits for its result (upstream's `Saga.Run`, Saga.ts).

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::saga::SagaExpected;
use alchemy_domain_test::story::{After, Scenario};

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ProbeEvent {
    ProbeStarted { signal: bool },
    ProbeAnswered { answer: String },
}

#[derive(Debug)]
pub struct Probe;
impl Aggregate for Probe {
    const NAME: &'static str = "Probe";
    type State = ();
    type Event = ProbeEvent;
    type Commands = (StartProbe, RecordAnswer);
    fn evolve((): (), _: &ProbeEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct StartProbe {
    pub id: String,
    pub signal: bool,
}
impl Command for StartProbe {
    const NAME: &'static str = "StartProbe";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<StartProbe> for Probe {
    fn target(command: &StartProbe) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &StartProbe, _: &Cx<'_>) -> Result<Vec<ProbeEvent>, Never> {
        Ok(vec![ProbeEvent::ProbeStarted { signal: cmd.signal }])
    }
    fn reply((): &(), _: &StartProbe) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RecordAnswer {
    pub id: String,
    pub answer: String,
}
impl Command for RecordAnswer {
    const NAME: &'static str = "RecordAnswer";
    type Rejection = Never;
    type Reply = ();
}
impl Handles<RecordAnswer> for Probe {
    fn target(command: &RecordAnswer) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &RecordAnswer, _: &Cx<'_>) -> Result<Vec<ProbeEvent>, Never> {
        Ok(vec![ProbeEvent::ProbeAnswered {
            answer: cmd.answer.clone(),
        }])
    }
    fn reply((): &(), _: &RecordAnswer) {}
}

/// A remote system the saga asks.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Ask {
    pub id: String,
}
impl Operation for Ask {
    const SYSTEM: &'static str = "Remote";
    const NAME: &'static str = "ask";
    type Output = bool;
    type Error = Never;
}

/// What a probe run waits for.
#[derive(Debug)]
pub struct Poke;
impl Signal for Poke {
    const NAME: &'static str = "poke";
    type Value = String;
}

/// Asks the remote system, then waits to be poked: what it was poked with is its result.
#[derive(Debug, Default)]
pub struct ProbeRun;
impl Saga for ProbeRun {
    const NAME: &'static str = "ProbeRun";
    type Input = ();
    type Output = String;
    type Rejection = String;
    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<String, String> {
        let ok = cx.call(Ask { id: key }).await.unwrap_or(false);
        let poked = cx.wait::<Poke>().await;
        if ok { Ok(poked) } else { Err(poked) }
    }
}

/// Starts a run per probe, and pokes it when the probe says so.
#[derive(Debug, Default)]
pub struct StartProbeRun;
impl Policy for StartProbeRun {
    const NAME: &'static str = "StartProbeRun";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Probe>();
    }
}

impl Reacts<Probe> for StartProbeRun {
    fn reacts_to(event: &ProbeEvent) -> bool {
        matches!(event, ProbeEvent::ProbeStarted { .. })
    }
    // Starting and signalling a run are immediate: nothing it awaits waits.
    async fn react(&self, cx: Effects, trigger: Trigger<Probe>) {
        if let ProbeEvent::ProbeStarted { signal } = trigger.event {
            let id = trigger.source.id();
            assert_eq!(
                cx.saga::<ProbeRun>(id).await.status(),
                SagaStatus::NotStarted
            );
            let run = cx.start::<ProbeRun>(id, ()).await;
            assert_eq!(run.status(), SagaStatus::Running);
            assert_eq!(run.key(), id);
            if signal {
                run.signal::<Poke>("from the policy".to_string());
            }
        }
    }
}

/// Waits for the run's result, and records it on the probe.
#[derive(Debug, Default)]
pub struct AwaitProbeRun;
impl Policy for AwaitProbeRun {
    const NAME: &'static str = "AwaitProbeRun";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Probe>();
    }
}

impl Reacts<Probe> for AwaitProbeRun {
    fn reacts_to(event: &ProbeEvent) -> bool {
        matches!(event, ProbeEvent::ProbeStarted { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Probe>) {
        let id = trigger.source.id();
        let answer = match cx.saga::<ProbeRun>(id).await.result().await {
            Ok(output) => format!("completed: {output}"),
            Err(rejection) => format!("rejected: {rejection}"),
        };
        let _ = cx
            .send(RecordAnswer {
                id: id.into(),
                answer,
            })
            .await;
    }
}

fn probes() -> Story {
    Story::new(
        Model::builder("Probes")
            .aggregate::<Probe>()
            .policy::<StartProbeRun>()
            .saga::<ProbeRun>()
            .build()
            .unwrap(),
    )
    .stub::<Ask>()
}

#[test]
fn a_policy_signals_a_run_before_it_waits() {
    let p1 = Probe::at("p-1");
    probes()
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: true,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: true }])
        .call(|ask: &Ask| ask.id == "p-1")
        .succeed::<Ask>(true)
        .saga::<ProbeRun>("p-1", SagaStatus::Completed("from the policy".into()))
        .check();
}

#[test]
fn without_the_policy_s_signal_the_run_waits_for_the_story_s() {
    let p1 = Probe::at("p-1");
    probes()
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: false,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: false }])
        .call(|ask: &Ask| ask.id == "p-1")
        .succeed::<Ask>(true)
        .saga::<ProbeRun>("p-1", SagaStatus::Running)
        .signal::<ProbeRun, Poke>("p-1", "from the story".into())
        .saga::<ProbeRun>("p-1", SagaStatus::Completed("from the story".into()))
        .check();
}

fn awaiting() -> Story {
    Story::new(
        Model::builder("Awaiting")
            .aggregate::<Probe>()
            .policy::<StartProbeRun>()
            .policy::<AwaitProbeRun>()
            .saga::<ProbeRun>()
            .build()
            .unwrap(),
    )
    .stub::<Ask>()
}

/// The waiting policy is declared first, so it asks for the result before the run starts.
fn awaiting_first() -> Story {
    Story::new(
        Model::builder("Awaiting")
            .aggregate::<Probe>()
            .policy::<AwaitProbeRun>()
            .policy::<StartProbeRun>()
            .saga::<ProbeRun>()
            .build()
            .unwrap(),
    )
    .stub::<Ask>()
}

#[test]
fn a_policy_waits_for_a_run_that_has_not_started_yet() {
    let p1 = Probe::at("p-1");
    awaiting_first()
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: true,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: true }])
        .call(|ask: &Ask| ask.id == "p-1")
        .succeed::<Ask>(true)
        .saga::<ProbeRun>("p-1", SagaStatus::Completed("from the policy".into()))
        .then(
            &p1,
            [ProbeEvent::ProbeAnswered {
                answer: "completed: from the policy".into(),
            }],
        )
        .check();
}

#[test]
fn a_policy_waits_for_a_run_s_result() {
    let p1 = Probe::at("p-1");
    awaiting()
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: false,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: false }])
        .call(|ask: &Ask| ask.id == "p-1")
        .succeed::<Ask>(false)
        .then_nothing(&p1)
        .signal::<ProbeRun, Poke>("p-1", "too late".into())
        .saga::<ProbeRun>("p-1", SagaStatus::Rejected("too late".into()))
        .then(
            &p1,
            [ProbeEvent::ProbeAnswered {
                answer: "rejected: too late".into(),
            }],
        )
        .check();
}

#[test]
fn a_run_that_dies_kills_the_policy_waiting_for_it() {
    let p1 = Probe::at("p-1");
    let failed = awaiting()
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: true,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: true }])
        .call(|ask: &Ask| ask.id == "p-1")
        .die::<Ask>("the line dropped")
        .saga::<ProbeRun>("p-1", SagaExpected::Died)
        .outcome()
        .expect_err("the waiting policy died");
    assert_eq!(
        failed.reason(),
        // Upstream's `Run.result` dies with the run's own defect.
        "a policy or projection failed: policy AwaitProbeRun ← ProbeStarted (Probe/p-1#1) died: the line dropped"
    );
}

/// A run that dies, and nothing waits for it.
fn dying() -> Scenario<After<StartProbe>> {
    let p1 = Probe::at("p-1");
    probes()
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: false,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: false }])
        .call(|ask: &Ask| ask.id == "p-1")
        .die::<Ask>("the line dropped")
}

#[test]
fn a_died_run_carries_its_defect() {
    dying()
        .saga::<ProbeRun>("p-1", SagaStatus::Died("the line dropped".into()))
        .check();
    dying().saga::<ProbeRun>("p-1", SagaExpected::Died).check();
}

#[test]
fn a_died_run_with_another_defect_fails_the_step() {
    let failed = dying()
        .saga::<ProbeRun>("p-1", SagaStatus::Died("the disk filled".into()))
        .outcome()
        .expect_err("the run died with another defect");
    assert_eq!(
        failed.reason(),
        "Saga: ProbeRun\n  expected Died(\"the disk filled\")\n  actual   Died(\"the line dropped\")"
    );
}

#[test]
fn a_policy_that_starts_a_saga_the_model_lacks_dies() {
    let p1 = Probe::at("p-1");
    let story = Story::new(
        Model::builder("Sagaless")
            .aggregate::<Probe>()
            .policy::<StartProbeRun>()
            .build()
            .unwrap(),
    );
    let failed = story
        .scenario()
        .when(StartProbe {
            id: "p-1".into(),
            signal: false,
        })
        .then(&p1, [ProbeEvent::ProbeStarted { signal: false }])
        .outcome()
        .expect_err("the policy dies");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy StartProbeRun ← ProbeStarted (Probe/p-1#1) died: the model Sagaless has no saga ProbeRun"
    );
}

/// A saga of another type that shares `ProbeRun`'s name: not the model's.
#[derive(Debug)]
pub struct Impostor;
impl Saga for Impostor {
    const NAME: &'static str = "ProbeRun";
    type Input = ();
    type Output = i64;
    type Rejection = i64;
    fn run(
        &self,
        _: Effects,
        _: String,
        (): (),
    ) -> impl std::future::Future<Output = Result<i64, i64>> {
        std::future::ready(Ok(0))
    }
}

#[test]
fn the_world_reads_a_run_only_as_the_model_s_own_saga() {
    // Before the run starts, while it runs and once it completes, `Impostor`
    // has no run: it is not the model's saga, whatever its name.
    let story = Story::new(
        Model::builder("Probes")
            .aggregate::<Probe>()
            .policy::<StartProbeRun>()
            .saga::<ProbeRun>()
            .invariant("NoImpostor", |world| {
                world.saga::<Impostor>("p-1") == SagaStatus::NotStarted
            })
            .sometimes("Completes", |world| {
                world.saga::<ProbeRun>("p-1") == SagaStatus::Completed("from the policy".into())
            })
            .build()
            .unwrap(),
    )
    .stub::<Ask>();
    Verify::new(&story)
        .commands([act(StartProbe {
            id: "p-1".into(),
            signal: true,
        })])
        .answers::<Ask>([Ok(true)])
        // A second start of the same probe: the policy's own assertion fails.
        .depth(1)
        .walks(0, 0)
        .check();
}
