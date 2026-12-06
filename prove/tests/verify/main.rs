//! The prover in `Verify`: a rule proved for every command stands as
//! `Proved`; one the proof breaks from a reachable state is found by the
//! search, as a story; one broken only from states no sequence reaches is
//! `Checked`, with why; and what the proof does not cover (a decision, a
//! service) is said. The `Ledger` the topics share is here.

macro_rules! command {
    ($command:ty) => {
        impl Command for $command {
            const NAME: &'static str = stringify!($command);
            type Rejection = &'static str;
            type Reply = ();
        }
    };
}

/// A ledger with the one command a test is about, under its own name: a
/// proof covers every command its aggregate lists.
macro_rules! ledger {
    ($aggregate:ident, $command:ty) => {
        pub struct $aggregate;
        impl Aggregate for $aggregate {
            const NAME: &'static str = stringify!($aggregate);
            type State = LedgerState;
            type Event = LedgerEvent;
            type Commands = $command;
            fn evolve(
                before: LedgerState,
                event: &LedgerEvent,
                envelope: &Envelope<'_>,
            ) -> LedgerState {
                Ledger::evolve(before, event, envelope)
            }
            fn invariants() -> Vec<Invariant<LedgerState>> {
                Ledger::invariants()
            }
        }
    };
}

mod account;
mod not_proved;
mod proved;
mod unreached;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{RuleId, Standing};

fn rule<'a>(
    report: &'a alchemy_domain_test::verify::Report,
    id: &RuleId,
) -> &'a alchemy_domain_test::verify::Rule {
    report
        .rules
        .iter()
        .find(|rule| rule.id == *id)
        .unwrap_or_else(|| panic!("no rule {id} in {report}"))
}

// ---------------------------------------------------------------- a ledger every rule of which is proved

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct LedgerState {
    pub balance: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum LedgerEvent {
    Moved { balance: Int },
}

#[derive(Debug)]
pub struct Ledger;

impl Aggregate for Ledger {
    const NAME: &'static str = "Ledger";
    type State = LedgerState;
    type Event = LedgerEvent;
    type Commands = (Deposit, Withdraw);
    fn evolve(_: LedgerState, event: &LedgerEvent, _: &Envelope<'_>) -> LedgerState {
        let LedgerEvent::Moved { balance } = event;
        LedgerState { balance: *balance }
    }
    fn invariants() -> Vec<Invariant<LedgerState>> {
        vec![Invariant::new("NonNegative", |s| s.balance >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Deposit {
    pub amount: Int,
}

command!(Deposit);

impl Handles<Deposit> for Ledger {
    fn target(_: &Deposit) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, c: &Deposit, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if c.amount <= 0 || c.amount > 1_000 || s.balance > 1_000_000 {
            return Err("out of range");
        }
        Ok(vec![LedgerEvent::Moved {
            balance: s.balance + c.amount,
        }])
    }
    fn reply(_: &LedgerState, _: &Deposit) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Withdraw {
    pub amount: Int,
}

command!(Withdraw);

impl Handles<Withdraw> for Ledger {
    fn target(_: &Withdraw) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, c: &Withdraw, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if c.amount <= 0 || c.amount > s.balance {
            return Err("not that much");
        }
        Ok(vec![LedgerEvent::Moved {
            balance: s.balance - c.amount,
        }])
    }
    fn reply(_: &LedgerState, _: &Withdraw) {}
}

fn ledger() -> Story {
    Story::new(
        Model::builder("Bank")
            .aggregate::<Ledger>()
            .build()
            .unwrap(),
    )
}

fn moves() -> Verify {
    Verify::new(&ledger())
        .commands([
            act(Deposit { amount: 50.into() }),
            act(Withdraw { amount: 30.into() }),
            act(Withdraw { amount: 80.into() }),
        ])
        .walks(5, 6)
}

fn rule_standing(report: &alchemy_domain_test::verify::Report, id: &RuleId) -> Standing {
    rule(report, id).standing
}
