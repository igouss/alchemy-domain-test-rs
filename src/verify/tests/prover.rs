//! `Verify` with a prover, without a solver: a stub stands in for one.

use super::counting::{Add, Count, Counter};
use crate::dynamic::{AggregateSpec, CommandSpec, Key, ModelSpec, Val};
use crate::prove::{CommandProof, Death, Fits, Gap, Proof, Row, RuleProof, Verdict};
use crate::snapshot::assert_snapshot;
use crate::story::Sending;
use crate::verify::Unproved;
use crate::verify::proving::{Comparison, Meaning, Proven, Prover};
use crate::verify::*;
use crate::{
    Aggregate, Block, Cx, Envelope, Exit, Handles, InMemory, Invariant, Model, Verify, act, rule,
};
use alchemy_domain_derive::story;
use std::any::TypeId;
use std::time::Duration;

/// Says what it is told to.
pub(super) struct Stub {
    aggregate: &'static str,
    /// The commands it gives a `CommandProof` of.
    commands: Vec<(&'static str, TypeId)>,
    /// The commands it gives the rule a `Row` of.
    rows: Vec<(&'static str, TypeId)>,
    verdict: Verdict,
    accepted: Option<bool>,
    dies: Option<Death>,
    meaning: Meaning,
}

impl Prover for Stub {
    fn aggregate(&self) -> &'static str {
        self.aggregate
    }
    fn prove(&self) -> Proven {
        let proof = Proof {
            aggregate: self.aggregate,
            commands: self
                .commands
                .iter()
                .map(|&(command, id)| CommandProof {
                    command,
                    id,
                    paths: 1,
                    accepted: self.accepted,
                    dies: self.dies.clone(),
                    not_translated: None,
                    incomplete: None,
                    elapsed: Duration::ZERO,
                })
                .collect(),
            fits: Fits {
                initial: true,
                commands: self
                    .commands
                    .iter()
                    .map(|&(command, id)| Row {
                        command,
                        id,
                        paths: 1,
                        verdict: Verdict::Proved,
                        elapsed: Duration::ZERO,
                    })
                    .collect(),
            },
            rules: vec![RuleProof {
                name: "NonNegative",
                kind: RuleKind::Invariant,
                initial: Some(true),
                commands: self
                    .rows
                    .iter()
                    .map(|&(command, id)| Row {
                        command,
                        id,
                        paths: 1,
                        verdict: self.verdict.clone(),
                        elapsed: Duration::ZERO,
                    })
                    .collect(),
            }],
            assumptions: Vec::new(),
            elapsed: Duration::ZERO,
        };
        Proven { proof, counterexamples: Vec::new() }
    }
    fn meanings(&self) -> Vec<(&'static str, Meaning)> {
        vec![("NonNegative", self.meaning.clone())]
    }
    fn compare(&self, _: &str, _: &str) -> Comparison {
        Comparison::Kept
    }
}

impl Verify {
    /// Prove with `prover`, as `Verify::prove` does with the feature's.
    pub(super) fn proved_by(mut self, prover: impl Prover + 'static) -> Self {
        self.of.provers.provers.push(Box::new(prover));
        self
    }
}

/// A verification of the counting model: adding 1 and -1, and two short walks.
pub(super) fn verify() -> Verify {
    let model = InMemory::new(Model::builder("Counting").aggregate(Count).build().unwrap());
    Verify::new(&model).commands([act(Add(1)), act(Add(-1))]).walks(2, 3)
}

#[story]
pub(super) fn stub(verdict: Verdict) -> Stub {
    let add = vec![("Add", TypeId::of::<Add>())];
    Stub {
        aggregate: "Count",
        commands: add.clone(),
        rows: add,
        verdict,
        accepted: Some(true),
        dies: None,
        meaning: Meaning::Read("shape 0".into()),
    }
}

/// A stub that proves the rule, and finds `Add` dies with `death`.
pub(super) fn dying(death: Death) -> Stub {
    Stub { dies: Some(death), ..stub(Verdict::Proved) }
}

#[test]
fn a_rule_the_prover_proves_is_proved() {
    let report = verify()
        .proved_by(stub(Verdict::Proved))
        .require_proved([RuleId::new("Count", "NonNegative")])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules()[0].standing(), Standing::Proved);
    assert_eq!(
        report.to_string(),
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\n  8 sequences run"
    );
}

#[test]
#[story]
fn a_rule_the_prover_does_not_decide_is_checked_and_says_why() {
    let not = verify()
        .proved_by(stub(Verdict::Unknown("too many paths")))
        .require_proved([RuleId::new("Count", "NonNegative")])
        .run()
        .expect_err("required, and only checked");
    assert_eq!(not.report().rules()[0].standing(), Standing::Checked);
    assert_snapshot!("a_rule_the_prover_does_not_decide_is_checked_and_says_why", not.message());
}

#[test]
fn a_command_never_accepted_and_a_proof_of_no_aggregate_fail() {
    let not = verify()
        .proved_by(Stub { accepted: Some(false), ..stub(Verdict::Proved) })
        .proved_by(Stub { aggregate: "Elsewhere", ..stub(Verdict::Proved) })
        .run()
        .expect_err("never accepted");
    assert_snapshot!("a_command_never_accepted_and_a_proof_of_no_aggregate_fail", not.message());
}

#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(rejection = &'static str)]
struct Take(i64);

/// `Count`'s rule, and a second command: `Add` and `Take`.
#[derive(Block)]
struct Purse;
impl Aggregate for Purse {
    type State = Counter;
    type Event = i64;
    type Commands = (Add, Take);
    fn evolve(_: Counter, value: &i64, _: &Envelope<'_>) -> Counter {
        Counter { value: *value }
    }
    fn invariants() -> Vec<Invariant<Counter>> {
        vec![Invariant::new("NonNegative", rule!(|c| c.value >= 0))]
    }
}
impl Handles<Add> for Purse {
    fn target(_: &Add) -> String {
        "p".into()
    }
    fn decide(state: &Counter, add: &Add, _: &Cx<'_>) -> Result<Vec<i64>, &'static str> {
        Ok(vec![state.value + add.0.max(0)])
    }
    fn reply(_: &Counter, _: &Add) {}
}
impl Handles<Take> for Purse {
    fn target(_: &Take) -> String {
        "p".into()
    }
    fn decide(state: &Counter, take: &Take, _: &Cx<'_>) -> Result<Vec<i64>, &'static str> {
        if take.0 > state.value {
            return Err("too much");
        }
        Ok(vec![state.value - take.0.max(0)])
    }
    fn reply(_: &Counter, _: &Take) {}
}

/// A hand-written prover of `Purse` that proves what it is told to.
fn purse(commands: &[(&'static str, TypeId)], rows: &[(&'static str, TypeId)]) -> Verify {
    let model = InMemory::new(Model::builder("Purses").aggregate(Purse).build().unwrap());
    Verify::new(&model).commands([act(Add(1)), act(Take(1))]).walks(0, 0).proved_by(Stub {
        aggregate: "Purse",
        commands: commands.to_vec(),
        rows: rows.to_vec(),
        ..stub(Verdict::Proved)
    })
}

#[test]
#[story]
fn a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named() {
    let add = ("Add", TypeId::of::<Add>());
    let take = ("Take", TypeId::of::<Take>());
    let gap = Some(Gap::Command { aggregate: "Purse", command: "Take" });
    // No proof of `Take` at all, and no row of it in the rule.
    let report = purse(&[add], &[add]).run().unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules()[0].standing(), Standing::Checked);
    assert!(
        matches!(&report.rules()[0].unproved(), Some(Unproved::NotCovered(found)) if Some(found) == gap.as_ref()),
        "{:?}",
        report.rules()[0].unproved()
    );
    assert_eq!(
        report.to_string(),
        "  ✓ Purse.NonNegative (invariant): checked, looked at 6 times\n      not proved: Take is a command of Purse that the proof does not cover: its prover left it out\n  6 sequences run"
    );
    // A proof of `Take`, and no row of it in the rule.
    let report = purse(&[add, take], &[add]).run().unwrap_or_else(|not| panic!("{not}"));
    assert!(
        matches!(&report.rules()[0].unproved(), Some(Unproved::NotCovered(found)) if Some(found) == gap.as_ref()),
        "{:?}",
        report.rules()[0].unproved()
    );
    // A row of `Take` in the rule, and no proof of it.
    let not = purse(&[add], &[add, take])
        .require_proved([RuleId::new("Purse", "NonNegative")])
        .run()
        .expect_err("required, and a command is left out");
    assert_snapshot!(
        "a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named",
        not.message()
    );
    // Matched by type, not by name: a command named `Take` of another type covers nothing.
    let report =
        purse(&[add, ("Take", TypeId::of::<Add>())], &[add, ("Take", TypeId::of::<Add>())])
            .run()
            .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules()[0].standing(), Standing::Checked);
    // Every command covered: proved.
    let report = purse(&[add, take], &[take, add]).run().unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules()[0].standing(), Standing::Proved);
}

#[test]
fn without_a_prover_nothing_is_proved() {
    let report = verify().run().unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules()[0].standing(), Standing::Checked);
    assert!(report.proofs().is_empty());
}

#[test]
fn two_provers_of_one_aggregate_fail() {
    let not = verify()
        .proved_by(stub(Verdict::Proved))
        .proved_by(stub(Verdict::Proved))
        .run()
        .expect_err("proved twice");
    assert_snapshot!("two_provers_of_one_aggregate_fail", not.message());
}

#[test]
#[story]
fn a_rule_the_prover_cannot_read_is_locked_as_written_and_says_so() {
    let file = std::env::temp_dir().join(format!("alchemy-unread-{}.lock", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let report = verify()
        .proved_by(Stub {
            meaning: Meaning::Unread("a symbolic Int formatted".into()),
            ..stub(Verdict::Proved)
        })
        .lock(&file)
        .lock_mode(LockMode::Check)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let written = std::fs::read_to_string(&file).expect("the lock file is written");
    let _ = std::fs::remove_file(&file);
    assert_snapshot!("a_rule_the_prover_cannot_read_is_locked_as_written_and_says_so", written);
    assert_eq!(report.unread(), vec!["Count.NonNegative: a symbolic Int formatted".to_string()]);
    assert_eq!(
        report.to_string(),
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\nLocked as written only, as the prover cannot read what they mean:\n  Count.NonNegative: a symbolic Int formatted\n  8 sequences run"
    );
}

/// A command of a model defined at run time has no type, so no proof covers it.
#[test]
#[story]
fn a_command_of_a_model_defined_at_run_time_is_covered_by_no_proof() {
    let mut count = AggregateSpec::new("Count", Val::new(0_i64), |_, _, _| Ok(())).invariant(
        "NonNegative",
        rule!(|state: &Val| Ok(state.downcast_ref::<i64>().is_some_and(|n| *n >= 0))),
    );
    count.commands.push(CommandSpec::new(
        "Add",
        |_| Ok("c".to_string()),
        |_, command, _| Ok(Exit::Success(vec![command.clone()])),
        |state, _, _| Ok(state.clone()),
    ));
    let model =
        ModelSpec::new("Counting").aggregate(count).build().expect("a model of specs builds");
    let add = Sending { key: Key::named("Add"), command: Val::new(Add(1)) };
    let report = Verify::new(&InMemory::new(model))
        .commands([Action { sending: add, at: None }])
        .walks(0, 0)
        .proved_by(stub(Verdict::Proved))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules()[0].standing(), Standing::Checked);
    let gap = Gap::Command { aggregate: "Count", command: "Add".to_string() };
    assert!(
        matches!(report.rules()[0].unproved(), Some(Unproved::NotCovered(found)) if *found == gap),
        "{:?}",
        report.rules()[0].unproved()
    );
}
