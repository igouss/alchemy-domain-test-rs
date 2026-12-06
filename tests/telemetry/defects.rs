//! What ends badly: a call that fails or dies, and a saga run that dies with
//! it. The bank's saga calls nothing, so the run that dies is here.

use super::*;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::telemetry::{Counter, SpanStatus};

fn exit(span: &RecordedSpan) -> &SpanExit {
    match &span.status {
        SpanStatus::Ended { exit, .. } => exit,
        SpanStatus::Open => panic!("{} is still open", span.name),
    }
}

#[test]
fn a_failed_call_ends_its_span_as_a_failure_and_counts_failed() {
    let (story, recorder) = traced();
    let a1 = Account::at("a-1");
    story
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .when(withdraw("a-1", 2000))
        .then(&a1, [withdrawn(2000, 3000)])
        .call(|score: &Score| score.amount == 2000)
        .fail::<Score>(ScoringUnavailable)
        .then_nothing(&a1)
        .check();

    let score = one(&recorder, "Domain.external FraudCheck.score");
    assert!(matches!(exit(&score), SpanExit::Failure(_)), "{score:?}");
    let failed = [
        (DomainAttribute::System, "FraudCheck"),
        (DomainAttribute::Operation, "score"),
        (DomainAttribute::Outcome, "failed"),
    ];
    assert_eq!(recorder.counter(Counter::ExternalCalls, &failed), 1);
    // The policy handled it: its run is fine.
    let policy = one(&recorder, "Domain.policy FraudScreening");
    assert_eq!(exit(&policy), &SpanExit::Success);
    let ran = [
        (DomainAttribute::Kind, "policy"),
        (DomainAttribute::Consumer, "FraudScreening"),
        (DomainAttribute::Outcome, "ok"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &ran), 1);
}

#[test]
fn a_run_that_dies_ends_as_a_defect_and_counts_it() {
    let recorder = Recorder::new();
    Story::new(lines())
        .stub::<Dial>()
        .telemetry(recorder.clone())
        .scenario()
        .start::<Calling>("c-1", ())
        .call(|dial: &Dial| dial.id == "c-1")
        .die::<Dial>("the line dropped")
        .saga::<Calling>("c-1", SagaStatus::Died("the line dropped".into()))
        .check();

    let run = one(&recorder, "Domain.saga Calling");
    let dial = one(&recorder, "Domain.external Remote.dial");
    assert_eq!(parent(&dial), Some(&run.context));
    for span in [&run, &dial] {
        assert!(
            matches!(exit(span), SpanExit::Defect(defect) if defect.contains("the line dropped")),
            "{span:?}"
        );
    }
    // Upstream counts a run by its failure's tag, and `ok` when it has none:
    // a run that died counts `defect` here.
    let died = [
        (DomainAttribute::Kind, "saga"),
        (DomainAttribute::Consumer, "Calling"),
        (DomainAttribute::Outcome, "defect"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &died), 1);
    let failed = [
        (DomainAttribute::System, "Remote"),
        (DomainAttribute::Operation, "dial"),
        (DomainAttribute::Outcome, "failed"),
    ];
    assert_eq!(recorder.counter(Counter::ExternalCalls, &failed), 1);
}

#[test]
fn an_interrupted_run_ends_its_span_interrupted_and_counts_ok() {
    let recorder = Recorder::new();
    let model = Model::builder("Holds").saga::<Holding>().build().unwrap();
    let host = Host::builder(model)
        .telemetry(recorder.clone())
        .build()
        .unwrap();
    host.start::<Holding>("h-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    host.interrupt::<Holding>("h-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status::<Holding>("h-1"), Ok(SagaStatus::Interrupted));
    let run = one(&recorder, "Domain.saga Holding");
    assert_eq!(exit(&run), &SpanExit::Interrupted);
    // Upstream's `outcomeOf` finds no failure in an interruption.
    let ran = [
        (DomainAttribute::Kind, "saga"),
        (DomainAttribute::Consumer, "Holding"),
        (DomainAttribute::Outcome, "ok"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &ran), 1);
}

/// What a held run waits for.
struct Release;
impl Signal for Release {
    const NAME: &'static str = "release";
    type Value = ();
}

/// Waits to be released.
#[derive(Default)]
struct Holding;
impl Saga for Holding {
    const NAME: &'static str = "Holding";
    type Input = ();
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Never> {
        cx.wait::<Release>().await;
        Ok(())
    }
}

/// A remote line a run dials.
#[derive(Clone, Debug, PartialEq, Message)]
struct Dial {
    id: String,
}
impl Operation for Dial {
    const SYSTEM: &'static str = "Remote";
    const NAME: &'static str = "dial";
    type Output = ();
    type Error = Never;
}

/// Dials, and is done.
#[derive(Default)]
struct Calling;
impl Saga for Calling {
    const NAME: &'static str = "Calling";
    type Input = ();
    type Output = ();
    type Rejection = Never;
    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<(), Never> {
        let _ = cx.call(Dial { id: key }).await;
        Ok(())
    }
}

fn lines() -> Model {
    Model::builder("Lines")
        .saga::<Calling>()
        .build()
        .expect("the lines are well defined")
}
