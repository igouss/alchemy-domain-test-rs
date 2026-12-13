//! An aggregate's `evolve` gets the event's envelope: its commit time,
//! sequence number, stream and command (upstream's `Envelope`, Aggregate.ts).

use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Message, Model, Story, story,
};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum WalletEvent {
    Withdrawn { amount: i64 },
}

/// What was withdrawn on the latest day, kept by commit time.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct WalletState {
    pub day: String,
    pub withdrawn_today: i64,
    /// Every envelope seen, as `stream#seq by command`.
    pub seen: Vec<String>,
}

#[derive(Debug, Block)]
pub(crate) struct Wallet;
impl Aggregate for Wallet {
    type State = WalletState;
    type Event = WalletEvent;
    type Commands = Withdraw;
    fn evolve(mut state: WalletState, event: &WalletEvent, envelope: &Envelope<'_>) -> WalletState {
        let WalletEvent::Withdrawn { amount } = event;
        let day = envelope.at().to_iso()[..10].to_string();
        state.withdrawn_today =
            if state.day == day { state.withdrawn_today + amount } else { *amount };
        state.day = day;
        assert_eq!(envelope.stream, format!("Wallet/{}", envelope.id));
        state.seen.push(format!("{}#{} by {}", envelope.stream, envelope.seq, envelope.command_id));
        state
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = WithdrawRejection)]
pub(crate) struct Withdraw {
    pub id: String,
    pub amount: i64,
}
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum WithdrawRejection {
    DailyLimit { left: i64 },
}
impl Handles<Withdraw> for Wallet {
    fn target(command: &Withdraw) -> String {
        command.id.clone()
    }
    fn decide(
        state: &WalletState,
        cmd: &Withdraw,
        cx: &Cx<'_>,
    ) -> Result<Vec<WalletEvent>, WithdrawRejection> {
        let today = if state.day == cx.now().to_iso()[..10] { state.withdrawn_today } else { 0 };
        if today + cmd.amount > 100 {
            return Err(WithdrawRejection::DailyLimit { left: 100 - today });
        }
        Ok(vec![WalletEvent::Withdrawn { amount: cmd.amount }])
    }
    fn reply(_: &WalletState, _: &Withdraw) {}
}

fn wallets() -> InMemory {
    InMemory::new(Model::builder("Wallets").aggregate(Wallet).build().unwrap())
}

#[story]
fn withdraw(amount: i64) -> Withdraw {
    Withdraw { id: "w-1", amount }
}

#[test]
#[story]
fn evolve_keeps_state_by_the_commit_time() {
    let w1 = Wallet::at("w-1");
    Story::new()
        .clock("2026-01-01T23:00:00Z")
        .given(&w1, [WalletEvent::Withdrawn { amount: 60 }])
        .when(withdraw(50))
        .rejected(WithdrawRejection::DailyLimit { left: 40 })
        .advance(Duration::from_hours(2))
        .when(withdraw(50))
        .then(&w1, [WalletEvent::Withdrawn { amount: 50 }])
        .state_is(&w1, |state| {
            state.day == "2026-01-02"
                && state.withdrawn_today == 50
                && state.seen.len() == 2
                && state.seen[0].starts_with("Wallet/w-1#1 by ")
                && state.seen[1].starts_with("Wallet/w-1#2 by ")
                && state.seen[0] != state.seen[1]
        })
        .check_on(&wallets());
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct Stamped;

/// Each envelope seen, as `command in flow`.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Stamps {
    pub flows: Vec<String>,
}

#[derive(Debug, Block)]
pub(crate) struct Stamper;
impl Aggregate for Stamper {
    type State = Stamps;
    type Event = Stamped;
    type Commands = Stamp;
    fn evolve(mut state: Stamps, _: &Stamped, envelope: &Envelope<'_>) -> Stamps {
        state.flows.push(format!("{} in {}", envelope.command_id, envelope.correlation_id));
        state
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = WithdrawRejection)]
pub(crate) struct Stamp {
    pub id: String,
}
impl Handles<Stamp> for Stamper {
    fn target(command: &Stamp) -> String {
        command.id.clone()
    }
    fn decide(_: &Stamps, _: &Stamp, _: &Cx<'_>) -> Result<Vec<Stamped>, WithdrawRejection> {
        Ok(vec![Stamped])
    }
    fn reply(_: &Stamps, _: &Stamp) {}
}

#[test]
#[story]
fn evolve_sees_the_command_and_the_flow_its_event_was_committed_in() {
    let s1 = Stamper::at("s-1");
    Story::new()
        .when(Stamp { id: "s-1" })
        .then(&s1, [Stamped])
        .when_as("mine", Stamp { id: "s-1" })
        .then(&s1, [Stamped])
        .state(&s1, Stamps { flows: vec!["story:1 in story:1", "mine in mine"] })
        .check_on(&InMemory::new(Model::builder("Stamps").aggregate(Stamper).build().unwrap()));
}
