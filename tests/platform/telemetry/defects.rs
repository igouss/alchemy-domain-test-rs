//! What ends badly: a call that fails or dies, and a saga run that dies with
//! it. The bank's saga calls nothing, so the run that dies is here.

use super::*;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::saga::{Executes, Operation, Saga, SagaStatus, Signal};
use alchemy_domain_test::telemetry::Counter;
use alchemy_domain_test::{Aggregate, Effects, Message, Model, Story, story};
use std::convert::Infallible;

#[test]
#[story]
fn a_failed_call_ends_its_span_as_a_failure_and_counts_failed() {
    let (story, recorder) = traced();
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 },
            ],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
        .call(Score { account_id: "a-1", amount: 60_000 })
        .fail::<Score>(ScoringUnavailable)
        .then_nothing(&a1)
        .check_on(&story);

    let score = one(&recorder, "Domain.external FraudCheck.score");
    assert_eq!(exit(&score), &SpanExit::Failure("ScoringUnavailable"));
    let failed = [
        (DomainAttribute::System, "FraudCheck"),
        (DomainAttribute::Operation, "score"),
        (DomainAttribute::Outcome, "failed"),
    ];
    assert_eq!(recorder.counter(Counter::ExternalCalls, &failed), 1);
    // The policy handled it: its run is fine.
    let policy = one(&recorder, "Domain.policy FraudReview");
    assert_eq!(exit(&policy), &SpanExit::Success);
    let ran = [
        (DomainAttribute::Kind, "policy"),
        (DomainAttribute::Consumer, "FraudReview"),
        (DomainAttribute::Outcome, "ok"),
    ];
    assert_eq!(recorder.counter(Counter::Runs, &ran), 1);
}

#[test]
#[story]
fn a_run_that_dies_ends_as_a_defect_and_counts_it() {
    let recorder = Recorder::new();
    Story::new()
        .start(Calling, "c-1", ())
        .call(Dial { id: "c-1" })
        .die::<Dial>("the line dropped")
        .saga(Calling, "c-1", SagaStatus::Died("the line dropped"))
        .check_on(&InMemory::new(lines()).stub::<Dial>().telemetry(recorder.clone()));

    let run = one(&recorder, "Domain.saga Calling");
    let dial = one(&recorder, "Domain.external Remote.dial");
    assert_eq!(parent(&dial), Some(&run.context));
    for span in [&run, &dial] {
        assert_eq!(exit(span), &SpanExit::Defect("the line dropped"), "{}", span.name);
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
    let model = Model::builder("Holds").saga(Holding, |_| Holding).build().unwrap();
    let host = Host::builder(model).telemetry(recorder.clone()).build().unwrap();
    host.start(Holding, "h-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    host.interrupt(Holding, "h-1").unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(Holding, "h-1").unwrap(), SagaStatus::Interrupted);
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

#[test]
#[story]
fn a_policy_run_left_on_an_unanswered_call_when_the_story_ends_is_not_counted() {
    let (story, recorder) = traced();
    let failed = Story::new()
        .given(
            &Account::at("a-1"),
            [
                opened_by("c-1"),
                AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 },
            ],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .outcome_on(&story)
        .expect_err("the call is left unanswered");
    assert_eq!(
        failed.reason(),
        "unanswered external system calls at the end of the story: [FraudCheck.score(Score { account_id: \"a-1\", amount: 60000 })]"
    );
    let review = one(&recorder, "Domain.policy FraudReview");
    assert_eq!(exit(&review), &SpanExit::Interrupted);
    let reviews = recorder.counters().into_iter().filter(|(counter, attributes, _)| {
        *counter == Counter::Runs
            && attributes
                .contains(&(DomainAttribute::Consumer, std::borrow::Cow::Borrowed("FraudReview")))
    });
    assert_eq!(reviews.count(), 0);
}

/// What a held run waits for.
#[derive(Signal)]
#[signal(name = "release")]
struct Release;

/// Waits to be released.
#[derive(Saga)]
struct Holding;

impl Executes<Holding> for Holding {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        cx.wait(Release).await;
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
    type Error = Infallible;
}

/// Dials, and is done.
#[derive(Saga)]
struct Calling;

impl Executes<Calling> for Calling {
    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<(), Infallible> {
        let _ = cx.call(Dial { id: key }).await;
        Ok(())
    }
}

fn lines() -> Model {
    Model::builder("Lines").saga(Calling, |_| Calling).build().expect("the lines are well defined")
}
