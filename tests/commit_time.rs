//! An aggregate's `evolve` gets the event's envelope: its commit time,
//! sequence number, stream and command (upstream's `Envelope`, Aggregate.ts).

use alchemy_domain_test::prelude::*;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum WalletEvent {
    Withdrawn { amount: i64 },
}

/// What was withdrawn on the latest day, kept by commit time.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct WalletState {
    pub day: String,
    pub withdrawn_today: i64,
    /// Every envelope seen, as `stream#seq by command`.
    pub seen: Vec<String>,
}

#[derive(Debug)]
pub struct Wallet;
impl Aggregate for Wallet {
    const NAME: &'static str = "Wallet";
    type State = WalletState;
    type Event = WalletEvent;
    type Commands = Withdraw;
    fn evolve(mut state: WalletState, event: &WalletEvent, envelope: &Envelope<'_>) -> WalletState {
        let WalletEvent::Withdrawn { amount } = event;
        let day = envelope.at().to_iso()[..10].to_string();
        state.withdrawn_today = if state.day == day {
            state.withdrawn_today + amount
        } else {
            *amount
        };
        state.day = day;
        assert_eq!(envelope.stream, format!("Wallet/{}", envelope.id));
        state.seen.push(format!(
            "{}#{} by {}",
            envelope.stream, envelope.seq, envelope.command_id
        ));
        state
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Withdraw {
    pub id: String,
    pub amount: i64,
}
#[derive(Clone, Debug, PartialEq, Message)]
pub enum WithdrawRejection {
    DailyLimit { left: i64 },
}
impl Command for Withdraw {
    const NAME: &'static str = "Withdraw";
    type Rejection = WithdrawRejection;
    type Reply = ();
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
        let today = if state.day == cx.now().to_iso()[..10] {
            state.withdrawn_today
        } else {
            0
        };
        if today + cmd.amount > 100 {
            return Err(WithdrawRejection::DailyLimit { left: 100 - today });
        }
        Ok(vec![WalletEvent::Withdrawn { amount: cmd.amount }])
    }
    fn reply(_: &WalletState, _: &Withdraw) {}
}

fn wallets() -> Story {
    Story::new(
        Model::builder("Wallets")
            .aggregate::<Wallet>()
            .build()
            .unwrap(),
    )
}

fn withdraw(amount: i64) -> Withdraw {
    Withdraw {
        id: "w-1".into(),
        amount,
    }
}

#[test]
fn evolve_keeps_state_by_the_commit_time() {
    let w1 = Wallet::at("w-1");
    wallets()
        .scenario()
        .clock(Timestamp::parse("2026-01-01T23:00:00Z").unwrap())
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
        .check();
}
