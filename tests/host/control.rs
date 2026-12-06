//! What happened on a host, as upstream's `Control` reads it: its
//! failures, the saga runs that died, and its commits.

use alchemy_domain_test::host::{Host, SagaError, block_on};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

/// The bank, its fraud check dying on every call.
fn broken_fraud_check() -> Host {
    Host::builder(bank())
        .adapter_exit::<Score, _, _>(|_| async {
            Exit::Die(Defect::new("the fraud check is down"))
        })
        .build()
        .unwrap()
}

#[test]
fn a_policy_whose_call_dies_is_one_of_the_failures_and_the_command_stands() {
    let host = broken_fraud_check();
    host.send(OpenAccount {
        account_id: "a-1".into(),
        owner: "sam".into(),
        tax_id: Redacted::new("tax-sam".into()),
    })
    .unwrap();
    host.send(DepositMoney {
        account_id: "a-1".into(),
        amount: 5000.into(),
    })
    .unwrap();
    // A large withdrawal: the fraud screening calls the check.
    host.send(WithdrawMoney {
        account_id: "a-1".into(),
        amount: 2000.into(),
    })
    .unwrap();
    assert_eq!(host.failures().len(), 0);
    block_on(host.settle()).unwrap();
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        ["policy FraudScreening ← MoneyWithdrawn (Account/a-1#3) died: the fraud check is down"]
    );
    assert_eq!(host.state(&Account::at("a-1")).balance, Int::from(3000));
}

/// Asks the fraud check once, and dies when it does.
#[derive(Default)]
struct Probe;

impl Saga for Probe {
    const NAME: &'static str = "Probe";
    type Input = ();
    type Output = Scored;
    type Rejection = ScoringUnavailable;

    async fn run(&self, cx: Effects, key: String, (): ()) -> Result<Scored, ScoringUnavailable> {
        cx.call(Score {
            account_id: key.as_str().into(),
            amount: 1.into(),
        })
        .await
    }
}

#[test]
fn a_saga_run_whose_call_dies_is_one_of_the_deaths() {
    let model = Model::builder("Probes").saga::<Probe>().build().unwrap();
    let host = Host::builder(model)
        .adapter_exit::<Score, _, _>(|_| async {
            Exit::Die(Defect::new("the fraud check is down"))
        })
        .build()
        .unwrap();
    host.start::<Probe>("p-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    let deaths = host.deaths();
    assert_eq!(deaths.len(), 1);
    assert_eq!(
        (deaths[0].saga.as_str(), deaths[0].key.as_str()),
        ("Probe", "p-1")
    );
    assert_eq!(deaths[0].defect, Defect::new("the fraud check is down"));
    assert_eq!(
        block_on(host.result::<Probe>("p-1")),
        Err(SagaError::Died(Defect::new("the fraud check is down")))
    );
}

/// What the fraud check's transport died with.
#[derive(Clone, Debug, PartialEq, Message)]
struct Outage {
    status: i64,
}

#[test]
fn a_died_run_keeps_the_typed_value_it_died_with() {
    let model = Model::builder("Probes").saga::<Probe>().build().unwrap();
    let host = Host::builder(model)
        .adapter_exit::<Score, _, _>(|_| async {
            Exit::Die(Defect::with_value(
                "503 from the fraud check",
                Outage { status: 503 },
            ))
        })
        .build()
        .unwrap();
    host.start::<Probe>("p-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    let Err(SagaError::Died(defect)) = block_on(host.result::<Probe>("p-1")) else {
        panic!("the run died");
    };
    // Compared as upstream compares `String(defect)`, read as the value it is.
    assert_eq!(defect, Defect::new("503 from the fraud check"));
    assert_eq!(defect.value::<Outage>(), Some(&Outage { status: 503 }));
    assert_eq!(
        host.deaths()[0].defect.value::<Outage>(),
        Some(&Outage { status: 503 })
    );
}

#[test]
fn every_commit_is_read_in_order() {
    let host = Host::builder(bank()).build().unwrap();
    for amount in [10, 20] {
        host.send(DepositMoney {
            account_id: "a-1".into(),
            amount: amount.into(),
        })
        .unwrap();
    }
    let commits: Vec<(String, u64)> = (host.commits().into_iter())
        .map(|commit| (commit.stream.to_string(), commit.seq))
        .collect();
    assert_eq!(
        commits,
        [("Account/a-1".into(), 1), ("Account/a-1".into(), 2)]
    );
}
