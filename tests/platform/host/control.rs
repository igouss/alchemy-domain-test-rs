//! What happened on a host, as upstream's `Control` reads it: its
//! failures, the saga runs that died, and its commits.

use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::saga::{Executes, Saga};
use alchemy_domain_test::{Aggregate, Defect, Effects, Exit, Int, Message, Model, story};
use bank_domain::*;

/// The bank, Sam's customer calling it, its fraud check dying on every call.
fn broken_fraud_check() -> Host {
    Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam".into()))
        .adapter_exit::<Score, _, _>(|_| async {
            Exit::Die(Defect::new("the fraud check is down"))
        })
        .build()
        .unwrap()
}

#[test]
#[story]
fn a_policy_whose_call_dies_is_one_of_the_failures_and_the_command_stands() {
    let host = broken_fraud_check();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 90_000 })
        .unwrap();
    // A withdrawal over the day's review threshold: the fraud review calls the check.
    host.send(WithdrawMoney { account_id: "a-1", amount: 60_000 }).unwrap();
    assert_eq!(host.failures().len(), 0);
    block_on(host.settle()).unwrap();
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        [
            "policy FraudReview ← DailyOutflowExceeded (DailyOutflow/a-1#1) died: the fraud check is down"
        ]
    );
    assert_eq!(host.state(&Account::at("a-1")).unwrap().balance(), Int::from(30_000));
}

/// Asks the fraud check once, and dies when it does.
#[derive(Saga)]
#[saga(output = Scored, rejection = ScoringUnavailable)]
struct Probe;

impl Executes<Probe> for Probe {
    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<Scored, ScoringUnavailable> {
        cx.call(Score { account_id: key.as_str().into(), amount: Int::new(1) }).await
    }
}

#[test]
fn a_saga_run_whose_call_dies_is_one_of_the_deaths() {
    let model = Model::builder("Probes").saga(Probe, |_| Probe).build().unwrap();
    let host = Host::builder(model)
        .adapter_exit::<Score, _, _>(|_| async {
            Exit::Die(Defect::new("the fraud check is down"))
        })
        .build()
        .unwrap();
    host.start(Probe, "p-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    let deaths = host.deaths();
    assert_eq!(deaths.len(), 1);
    assert_eq!((deaths[0].saga.as_str(), deaths[0].key.as_str()), ("Probe", "p-1"));
    assert_eq!(deaths[0].defect, Defect::new("the fraud check is down"));
    let Err(HostError::Died(defect)) = block_on(host.result(Probe, "p-1")) else {
        panic!("the run died");
    };
    assert_eq!(defect, Defect::new("the fraud check is down"));
}

/// What the fraud check's transport died with.
#[derive(Clone, Debug, PartialEq, Message)]
struct Outage {
    status: i64,
}

#[test]
fn a_died_run_keeps_the_typed_value_it_died_with() {
    let model = Model::builder("Probes").saga(Probe, |_| Probe).build().unwrap();
    let host = Host::builder(model)
        .adapter_exit::<Score, _, _>(|_| async {
            Exit::Die(Defect::with_value("503 from the fraud check", Outage { status: 503 }))
        })
        .build()
        .unwrap();
    host.start(Probe, "p-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    let Err(HostError::Died(defect)) = block_on(host.result(Probe, "p-1")) else {
        panic!("the run died");
    };
    // Compared as upstream compares `String(defect)`, read as the value it is.
    assert_eq!(defect, Defect::new("503 from the fraud check"));
    assert_eq!(defect.value::<Outage>(), Some(&Outage { status: 503 }));
    assert_eq!(host.deaths()[0].defect.value::<Outage>(), Some(&Outage { status: 503 }));
}

#[test]
#[story]
fn every_commit_is_read_in_order() {
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("sam")).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 10 }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 20 }).unwrap();
    let commits: Vec<(String, u64)> = (host.commits().into_iter())
        .map(|commit| (commit.stream.to_string(), commit.seq))
        .collect();
    assert_eq!(
        commits,
        [("Account/a-1".into(), 1), ("Account/a-1".into(), 2), ("Account/a-1".into(), 3)]
    );
}

#[test]
#[story]
fn a_call_to_an_operation_the_host_has_no_adapter_for_dies() {
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("sam")).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 90_000 })
        .unwrap();
    host.send(WithdrawMoney { account_id: "a-1", amount: 60_000 }).unwrap();
    block_on(host.settle()).unwrap();
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        [
            "policy FraudReview ← DailyOutflowExceeded (DailyOutflow/a-1#1) died: FraudCheck.score is called, and the host has no adapter for it"
        ]
    );
}
