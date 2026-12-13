//! Decisions sent at once (Decision.test.ts): a policy that sends many at once overdraws no
//! account, and of registrations racing for one username exactly one wins.

use super::decisions::{Account, AccountEvent, Balance, Deposit, Transfer, TransferMoney};
use super::settle;
use alchemy_domain_test::effects::all;
use alchemy_domain_test::host::Host;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, Message, Model, Policy, Reacts,
    Redacted, Trigger,
};
use bank_domain::{
    ClaimState, CurrentActor, Customer, CustomerState, RegisterCustomer, Registration,
    UsernameClaim,
};
use std::convert::Infallible;

/// Sends ten transfers of 30 from the account a deposit reaches, all at once.
#[derive(Policy)]
#[policy(sources(Account))]
struct SpendTenTimes;

impl Reacts<Account> for SpendTenTimes {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::Deposited { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let from = trigger.source.id().to_string();
        let transfer = || TransferMoney { from: from.clone(), to: "b".into(), amount: 30 };
        all((0..10).map(|_| cx.send(transfer()))).await;
    }
}

/// Upstream: Decision.test.ts "concurrent transfers never overdraw"
#[test]
fn transfers_sent_at_once_never_overdraw() {
    let model = Model::builder("Transfers")
        .aggregate(Account)
        .decision(Transfer)
        .policy(|_| SpendTenTimes)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(Deposit { account: "a".into(), amount: 100 }).unwrap();
    settle(&host);
    assert_eq!(host.state(&Account::at("a")).unwrap(), Balance { balance: 10 });
    assert_eq!(host.state(&Account::at("b")).unwrap(), Balance { balance: 90 });
}

#[derive(Clone, Debug, PartialEq, Message)]
enum RaceEvent {
    Started,
}

/// What starts the race.
#[derive(Block)]
struct Race;

impl Aggregate for Race {
    type State = ();
    type Event = RaceEvent;
    type Commands = StartRace;
    fn evolve((): (), _: &RaceEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct StartRace;

impl Handles<StartRace> for Race {
    fn target(_: &StartRace) -> String {
        "race".to_string()
    }
    fn decide((): &(), _: &StartRace, _: &Cx<'_>) -> Result<Vec<RaceEvent>, Infallible> {
        Ok(vec![RaceEvent::Started])
    }
    fn reply((): &(), _: &StartRace) {}
}

/// Registers eight customers under the username "sam", all at once.
#[derive(Policy)]
#[policy(sources(Race))]
struct RegisterEight;

impl Reacts<Race> for RegisterEight {
    async fn react(&self, cx: Effects, _: Trigger<Race>) {
        let cx = cx.with(CurrentActor::System("bank".into()));
        let register = |i: usize| RegisterCustomer {
            customer_id: format!("r-{i}").into(),
            name: "Racer".into(),
            username: "sam".into(),
            tax_id: Redacted::new(format!("tax-{i}").into()),
        };
        all((0..8).map(|i| cx.send(register(i)))).await;
    }
}

/// Upstream: Decision.test.ts "racing registrations for one username: exactly one wins"
#[test]
fn registrations_racing_for_one_username_let_exactly_one_win() {
    let model = Model::builder("Registrations")
        .aggregate(Customer)
        .aggregate(UsernameClaim)
        .decision(Registration)
        .aggregate(Race)
        .policy(|_| RegisterEight)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(StartRace).unwrap();
    settle(&host);
    let registered: Vec<String> = (0..8)
        .map(|i| format!("r-{i}"))
        .filter(|id| host.state(&Customer::at(id.as_str())).unwrap() != CustomerState::New)
        .collect();
    let [winner] = registered.as_slice() else { panic!("{registered:?} registered") };
    assert_eq!(
        host.state(&UsernameClaim::at("sam")).unwrap(),
        ClaimState::Claimed { customer_id: winner.as_str().into() }
    );
}
