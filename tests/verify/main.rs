//! The prover in `Verify`: a rule proved for every command stands as
//! `Proved`; one the proof breaks from a reachable state is found by the
//! search, as a story; one broken only from states no sequence reaches is
//! `Checked`, with why; and what the proof does not cover (a decision, a
//! service) is said. The `Ledger` the topics share is here.

/// A ledger with the one command a test is about, under its own name: a
/// proof covers every command its aggregate lists.
macro_rules! ledger {
    ($aggregate:ident, $command:ty) => {
        #[derive(::alchemy_domain_test::Block)]
        pub(crate) struct $aggregate;
        impl ::alchemy_domain_test::Aggregate for $aggregate {
            type State = LedgerState;
            type Event = LedgerEvent;
            type Commands = $command;
            fn evolve(
                before: LedgerState,
                event: &LedgerEvent,
                envelope: &::alchemy_domain_test::Envelope<'_>,
            ) -> LedgerState {
                <Ledger as ::alchemy_domain_test::Aggregate>::evolve(before, event, envelope)
            }
            fn invariants() -> Vec<::alchemy_domain_test::Invariant<LedgerState>> {
                <Ledger as ::alchemy_domain_test::Aggregate>::invariants()
            }
        }
    };
}

mod account;
mod contact;
mod not_proved;
mod proved;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod unreached;

use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, DefinitionError, Envelope, Handles, InMemory, Int, Invariant,
    Message, Model, Symbolic, Verify, act, rule, story,
};

fn rule<'a>(
    report: &'a alchemy_domain_test::verify::Report,
    id: &RuleId,
) -> &'a alchemy_domain_test::verify::Rule {
    report.rule(id).unwrap_or_else(|| panic!("no rule {id} in {report}"))
}

// ---------------------------------------------------------------- a ledger every rule of which is proved

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
struct LedgerState {
    balance: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum LedgerEvent {
    Moved { balance: Int },
}

#[derive(Debug, Block)]
struct Ledger;

impl Aggregate for Ledger {
    type State = LedgerState;
    type Event = LedgerEvent;
    type Commands = (Deposit, Withdraw);
    fn evolve(_: LedgerState, event: &LedgerEvent, _: &Envelope<'_>) -> LedgerState {
        let LedgerEvent::Moved { balance } = event;
        LedgerState { balance: *balance }
    }
    fn invariants() -> Vec<Invariant<LedgerState>> {
        vec![Invariant::new("NonNegative", rule!(|s| s.balance >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
struct Deposit {
    amount: Int,
}

impl Handles<Deposit> for Ledger {
    fn target(_: &Deposit) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, c: &Deposit, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if c.amount <= 0 || c.amount > 1_000 || s.balance > 1_000_000 {
            return Err("out of range");
        }
        Ok(vec![LedgerEvent::Moved { balance: s.balance + c.amount }])
    }
    fn reply(_: &LedgerState, _: &Deposit) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
struct Withdraw {
    amount: Int,
}

impl Handles<Withdraw> for Ledger {
    fn target(_: &Withdraw) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, c: &Withdraw, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if c.amount <= 0 || c.amount > s.balance {
            return Err("not that much");
        }
        Ok(vec![LedgerEvent::Moved { balance: s.balance - c.amount }])
    }
    fn reply(_: &LedgerState, _: &Withdraw) {}
}

fn ledger() -> Result<InMemory, DefinitionError> {
    Model::builder("Bank").aggregate(Ledger).build().map(InMemory::new)
}

#[story]
fn moves() -> Result<Verify, DefinitionError> {
    Ok(Verify::new(&ledger()?)
        .commands([
            act(Deposit { amount: 50 }),
            act(Withdraw { amount: 30 }),
            act(Withdraw { amount: 80 }),
        ])
        .walks(5, 6))
}

fn rule_standing(report: &alchemy_domain_test::verify::Report, id: &RuleId) -> Standing {
    rule(report, id).standing()
}
