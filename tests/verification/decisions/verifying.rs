//! `Verify` sends a decision's command like any other, and holds each step a decision takes to
//! its own rules (upstream's decision `transitions`).

use super::in_memory;
use crate::snapshot::assert_snapshot;
use crate::transfers::{Deposit, TransferMoney, transfer};
use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::decision::{Decision, DecisionTransition, Slot};
use alchemy_domain_test::verify::Unproved;
use alchemy_domain_test::verify::{LockMode, NotVerified, Report, RuleId, RuleKind, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Message, Model, RequestContext,
    Story, Verify, act, rule, story,
};
use std::convert::Infallible;
use std::path::Path;

#[test]
#[story]
fn verify_runs_a_decisions_command_like_any_other() {
    // Each account's rule holds of what decisions record on it, and the
    // transfer's own rule of each transfer.
    let report = Verify::new(&in_memory())
        .commands([
            act(Deposit { account: "a", amount: 10 }),
            act(transfer(10)),
            act(TransferMoney { from: "b", to: "a", amount: 5 }),
        ])
        .run()
        .expect("the model keeps its rules");
    let conserved = report
        .rule(&RuleId::new("TransferMoney", "MoneyIsConserved"))
        .expect("the transfer's rule is in the report");
    assert_eq!(conserved.kind(), RuleKind::DecisionTransition);
    assert_eq!(conserved.standing(), Standing::Checked);
    assert_eq!(conserved.seen(), 827);
    assert!(matches!(conserved.unproved(), Some(Unproved::Decision)));
}

/// The transfers, verified against the lock `file` in `mode`.
#[story]
fn transfers_locked(file: &Path, mode: LockMode) -> Result<Report, NotVerified> {
    Verify::new(&in_memory())
        .commands([act(Deposit { account: "a", amount: 10 }), act(transfer(10))])
        .walks(0, 0)
        .lock(file)
        .lock_mode(mode)
        .run()
}

/// Upstream's lock keeps a decision's transitions as it keeps every rule: as they are written.
/// One whose text changed fails against it, `Update` relocks it, and a text a formatter changed
/// holds.
#[test]
fn a_decisions_rule_is_locked_as_it_is_written() {
    let file = std::env::temp_dir()
        .join(format!("alchemy-decisions-{}", std::process::id()))
        .join("transfers.lock");
    let _ = std::fs::remove_file(&file);
    transfers_locked(&file, LockMode::Check).unwrap_or_else(|not| panic!("{not}"));
    let locked = std::fs::read_to_string(&file).expect("the lock is written");
    assert_snapshot!("a_decisions_rule_is_locked_as_it_is_written", locked);
    let conserved = "total(step.after()) == total(step.before())";
    std::fs::write(&file, locked.replace(conserved, "total(step.after()) <= total(step.before())"))
        .expect("the lock is written");
    let not = transfers_locked(&file, LockMode::Check).expect_err("the rule changed");
    assert_snapshot!("a_decisions_rule_is_locked_as_it_is_written_changed", not.message());
    let report = transfers_locked(&file, LockMode::Update).unwrap_or_else(|not| panic!("{not}"));
    let relocked = report.relocked();
    assert_eq!(
        relocked,
        [
            "TransferMoney.MoneyIsConserved changed from the rule locked in transfers.lock: only an invariant or a transition of an aggregate is compared with the one it was"
        ]
    );
    assert_eq!(std::fs::read_to_string(&file).expect("the lock is written"), locked);
    let reflowed = locked.replace(conserved, "total(step.after())\n      == total(step.before(),)");
    std::fs::write(&file, reflowed).expect("the lock is written");
    let held = transfers_locked(&file, LockMode::Ci);
    let _ = std::fs::remove_file(&file);
    held.unwrap_or_else(|not| panic!("{not}"));
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum PurseEvent {
    Paid { amount: i64 },
    Got { amount: i64 },
}

/// What a purse holds; it may go below zero.
#[derive(Block)]
pub(super) struct Purse;

impl Aggregate for Purse {
    type State = i64;
    type Event = PurseEvent;
    type Commands = ();
    fn evolve(held: i64, event: &PurseEvent, _: &Envelope<'_>) -> i64 {
        match event {
            PurseEvent::Paid { amount } => held - amount,
            PurseEvent::Got { amount } => held + amount,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct PayWithFee {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

/// Takes a fee of 1 that it gives no one: money is not conserved.
pub(super) struct Fee;

impl Decision for Fee {
    type Command = PayWithFee;
    type Reads = (Slot<Purse>, Slot<Purse>);
    fn reads(cmd: &PayWithFee) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &PayWithFee,
        _: &Cx<'_>,
    ) -> Result<(), Infallible> {
        from.record(PurseEvent::Paid { amount: cmd.amount + 1 });
        to.record(PurseEvent::Got { amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &PayWithFee) {}
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "MoneyIsConserved",
            rule!(|step| {
                let total = |(from, to): &Self::Reads| from.state() + to.state();
                total(step.after()) == total(step.before())
            }),
        )]
    }
}

#[test]
#[story]
fn a_story_holds_no_step_to_a_decisions_rule() {
    // As upstream's: nothing runs a decision's `transitions` as a command arrives.
    let model = Model::builder("Fees").aggregate(Purse).decision(Fee).build().unwrap();
    Story::new()
        .when(PayWithFee { from: "a", to: "b", amount: 1 })
        .then(&Purse::at("a"), [PurseEvent::Paid { amount: 2 }])
        .then(&Purse::at("b"), [PurseEvent::Got { amount: 1 }])
        .check_on(&InMemory::new(model));
}

#[test]
#[story]
fn a_step_that_breaks_a_decisions_rule_is_found_with_its_story() {
    let model = Model::builder("Fees").aggregate(Purse).decision(Fee).build().unwrap();
    let failed = Verify::new(&InMemory::new(model))
        .commands([act(PayWithFee { from: "a", to: "b", amount: 1 })])
        .run()
        .expect_err("a fee is not conserved");
    assert_snapshot!(
        "a_step_that_breaks_a_decisions_rule_is_found_with_its_story",
        failed.message()
    );
}

/// Who pays: provided by the caller.
#[derive(Clone, Debug)]
pub(super) struct Payer {
    pub purse: String,
}

impl RequestContext for Payer {}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = Payer)]
pub(super) struct PayFor {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

/// Pays from one purse into another, as much as the command says.
pub(super) struct Paying;

impl Decision for Paying {
    type Command = PayFor;
    type Reads = (Slot<Purse>, Slot<Purse>);
    fn reads(cmd: &PayFor) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(
        (from, to): &mut Self::Reads,
        cmd: &PayFor,
        _: &Cx<'_, Payer>,
    ) -> Result<(), Infallible> {
        from.record(PurseEvent::Paid { amount: cmd.amount });
        to.record(PurseEvent::Got { amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &PayFor) {}
    fn transitions() -> Vec<DecisionTransition<Self>> {
        vec![DecisionTransition::new(
            "EachStepIsWhatItSays",
            rule!(|step| {
                let cmd = step.command();
                let paid = [
                    PurseEvent::Paid { amount: cmd.amount },
                    PurseEvent::Got { amount: cmd.amount },
                ];
                step.events_of(Purse) == paid
                    && step.get::<Payer>().is_some_and(|payer| payer.purse == cmd.from)
            }),
        )]
    }
}

#[test]
#[story]
fn a_decisions_rule_reads_the_command_its_events_and_its_context() {
    let model = Model::builder("Payments").aggregate(Purse).decision(Paying).build().unwrap();
    let report = Verify::new(&InMemory::new(model))
        .provide(Payer { purse: "a" })
        .commands([act(PayFor { from: "a", to: "b", amount: 3 })])
        .run()
        .expect("each step is what it says");
    let rule = report
        .rule(&RuleId::new("PayFor", "EachStepIsWhatItSays"))
        .expect("the payment's rule is in the report");
    assert_eq!(rule.standing(), Standing::Checked);
    assert!(rule.seen() > 0);
}

/// Money in a till: nothing takes from it, or its rule is broken.
#[derive(Block)]
pub(super) struct Till;

impl Aggregate for Till {
    type State = i64;
    type Event = PurseEvent;
    type Commands = ();
    fn evolve(held: i64, event: &PurseEvent, _: &Envelope<'_>) -> i64 {
        match event {
            PurseEvent::Paid { amount } => held - amount,
            PurseEvent::Got { amount } => held + amount,
        }
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new("NothingIsTaken", rule!(|step| step.command::<Take>().is_none()))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Take {
    pub till: String,
    pub amount: i64,
}

/// Takes from a till.
pub(super) struct Taking;

impl Decision for Taking {
    type Command = Take;
    type Reads = Slot<Till>;
    fn reads(cmd: &Take) -> String {
        cmd.till.clone()
    }
    fn decide(till: &mut Self::Reads, cmd: &Take, _: &Cx<'_>) -> Result<(), Infallible> {
        till.record(PurseEvent::Paid { amount: cmd.amount });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Take) {}
}

#[test]
#[story]
fn an_aggregates_rule_is_held_to_what_a_decision_records_with_its_command() {
    let model = Model::builder("Tills").aggregate(Till).decision(Taking).build().unwrap();
    let failed = Verify::new(&InMemory::new(model))
        .commands([act(Take { till: "t", amount: 1 })])
        .run()
        .expect_err("a take breaks the till's rule");
    assert_snapshot!(
        "an_aggregates_rule_is_held_to_what_a_decision_records_with_its_command",
        failed.message()
    );
}

/// A jar: no step may put more than one thing in it.
#[derive(Block)]
pub(super) struct Jar;

impl Aggregate for Jar {
    type State = i64;
    type Event = PurseEvent;
    type Commands = (Drop, Pour);
    fn evolve(held: i64, event: &PurseEvent, _: &Envelope<'_>) -> i64 {
        match event {
            PurseEvent::Paid { amount } => held - amount,
            PurseEvent::Got { amount } => held + amount,
        }
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new("OneEventAStep", rule!(|step| step.events().len() <= 1))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Drop {
    pub jar: String,
}

impl Handles<Drop> for Jar {
    fn target(command: &Drop) -> String {
        command.jar.clone()
    }
    fn decide(_: &i64, _: &Drop, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Infallible> {
        Ok(vec![PurseEvent::Got { amount: 1 }])
    }
    fn reply(_: &i64, _: &Drop) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Pour {
    pub jar: String,
}

impl Handles<Pour> for Jar {
    fn target(command: &Pour) -> String {
        command.jar.clone()
    }
    fn decide(_: &i64, _: &Pour, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Infallible> {
        Ok(vec![PurseEvent::Got { amount: 1 }, PurseEvent::Got { amount: 1 }])
    }
    fn reply(_: &i64, _: &Pour) {}
}

#[test]
#[story]
fn a_transition_reads_the_events_a_step_recorded() {
    let jars = || InMemory::new(Model::builder("Jars").aggregate(Jar).build().unwrap());
    let one_event = RuleId::new("Jar", "OneEventAStep");
    let dropped = Verify::new(&jars())
        .commands([act(Drop { jar: "j" })])
        .walks(0, 0)
        .run()
        .expect("a drop records one event a step");
    let rule = dropped.rule(&one_event).expect("the jar's rule");
    assert_eq!(rule.standing(), Standing::Checked);
    let poured = Verify::new(&jars())
        .commands([act(Drop { jar: "j" }), act(Pour { jar: "j" })])
        .walks(0, 0)
        .run()
        .expect_err("a pour records two events in one step");
    let rule = poured.report().rule(&one_event).expect("the jar's rule");
    assert_eq!(rule.standing(), Standing::Broken);
}
