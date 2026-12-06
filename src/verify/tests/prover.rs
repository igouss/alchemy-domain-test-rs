//! `Verify` with a prover, without a solver: a stub stands in for one.

use crate::prelude::*;
use crate::verify::prover::{
    CommandProof, Comparison, Death, Fits, Gap, Proof, Proven, Row, RuleProof, Unproved, Verdict,
};
use crate::verify::*;
use std::any::TypeId;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, alchemy_domain_derive::Message)]
pub(super) struct Counter {
    value: i64,
}

pub(super) struct Count;
impl Aggregate for Count {
    const NAME: &'static str = "Count";
    type State = Counter;
    type Event = i64;
    type Commands = Add;
    fn evolve(_: Counter, value: &i64, _: &Envelope<'_>) -> Counter {
        Counter { value: *value }
    }
    fn invariants() -> Vec<Invariant<Counter>> {
        vec![Invariant::new("NonNegative", |c| c.value >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
pub(super) struct Add(pub(super) i64);
impl Command for Add {
    const NAME: &'static str = "Add";
    type Rejection = &'static str;
    type Reply = ();
}
impl Handles<Add> for Count {
    fn target(_: &Add) -> String {
        "c".into()
    }
    fn decide(state: &Counter, add: &Add, _: &Cx<'_>) -> Result<Vec<i64>, &'static str> {
        if add.0 <= 0 {
            return Err("not positive");
        }
        Ok(vec![state.value + add.0])
    }
    fn reply(_: &Counter, _: &Add) {}
}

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
            contexts: Vec::new(),
            assumptions: Vec::new(),
            elapsed: Duration::ZERO,
        };
        Proven {
            proof,
            counterexamples: Vec::new(),
        }
    }
    fn meanings(&self) -> Vec<(&'static str, Meaning)> {
        vec![("NonNegative", self.meaning.clone())]
    }
    fn compare(&self, _: &str, _: &str) -> Comparison {
        Comparison::Kept
    }
}

pub(super) fn verify() -> Verify {
    let story = Story::new(
        Model::builder("Counting")
            .aggregate::<Count>()
            .build()
            .unwrap(),
    );
    Verify::new(&story)
        .commands([act(Add(1)), act(Add(-1))])
        .walks(2, 3)
}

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
    Stub {
        dies: Some(death),
        ..stub(Verdict::Proved)
    }
}

#[test]
fn a_rule_the_prover_proves_is_proved() {
    let report = verify()
        .prove(stub(Verdict::Proved))
        .require_proved([RuleId::new("Count", "NonNegative")])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules[0].standing, Standing::Proved);
    assert_eq!(
        report.to_string(),
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\n  8 sequences run"
    );
}

#[test]
fn a_rule_the_prover_does_not_decide_is_checked_and_says_why() {
    let not = verify()
        .prove(stub(Verdict::Unknown("too many paths".into())))
        .require_proved([RuleId::new("Count", "NonNegative")])
        .run()
        .expect_err("required, and only checked");
    assert_eq!(not.report.rules[0].standing, Standing::Checked);
    assert_eq!(
        not.message,
        [
            "Count.NonNegative is required to be proved, and is only checked",
            "",
            "  ✓ Count.NonNegative (invariant): checked, looked at 7 times",
            "      not proved for Add: not decided: too many paths",
            "  8 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn a_command_never_accepted_and_a_proof_of_no_aggregate_fail() {
    let not = verify()
        .prove(Stub {
            accepted: Some(false),
            ..stub(Verdict::Proved)
        })
        .prove(Stub {
            aggregate: "Elsewhere",
            ..stub(Verdict::Proved)
        })
        .run()
        .expect_err("never accepted");
    assert_eq!(
        not.message,
        [
            "Count.Add is never accepted: no state the invariants allow lets it record an event",
            "a proof is of Elsewhere, which is not an aggregate of the model Counting",
            "",
            "  ✓ Count.NonNegative (invariant): proved, looked at 7 times",
            "  8 sequences run",
        ]
        .join("\n")
    );
}

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Take(i64);
impl Command for Take {
    const NAME: &'static str = "Take";
    type Rejection = &'static str;
    type Reply = ();
}

/// `Count`'s rule, and a second command: `Add` and `Take`.
struct Purse;
impl Aggregate for Purse {
    const NAME: &'static str = "Purse";
    type State = Counter;
    type Event = i64;
    type Commands = (Add, Take);
    fn evolve(_: Counter, value: &i64, _: &Envelope<'_>) -> Counter {
        Counter { value: *value }
    }
    fn invariants() -> Vec<Invariant<Counter>> {
        vec![Invariant::new("NonNegative", |c| c.value >= 0)]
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
    let story = Story::new(
        Model::builder("Purses")
            .aggregate::<Purse>()
            .build()
            .unwrap(),
    );
    Verify::new(&story)
        .commands([act(Add(1)), act(Take(1))])
        .walks(0, 0)
        .prove(Stub {
            aggregate: "Purse",
            commands: commands.to_vec(),
            rows: rows.to_vec(),
            ..stub(Verdict::Proved)
        })
}

#[test]
fn a_command_a_prover_leaves_out_keeps_the_rule_unproved_and_is_named() {
    let add = ("Add", TypeId::of::<Add>());
    let take = ("Take", TypeId::of::<Take>());
    let gap = Some(Gap::Command {
        aggregate: "Purse",
        command: "Take".to_string(),
    });
    // No proof of `Take` at all, and no row of it in the rule.
    let report = purse(&[add], &[add])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules[0].standing, Standing::Checked);
    assert!(
        matches!(&report.rules[0].unproved, Some(Unproved::NotCovered(found)) if Some(found) == gap.as_ref()),
        "{:?}",
        report.rules[0].unproved
    );
    assert_eq!(
        report.to_string(),
        "  ✓ Purse.NonNegative (invariant): checked, looked at 6 times\n      not proved: Take is a command of Purse that the proof does not cover: its prover left it out\n  6 sequences run"
    );
    // A proof of `Take`, and no row of it in the rule.
    let report = purse(&[add, take], &[add])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert!(
        matches!(&report.rules[0].unproved, Some(Unproved::NotCovered(found)) if Some(found) == gap.as_ref()),
        "{:?}",
        report.rules[0].unproved
    );
    // A row of `Take` in the rule, and no proof of it.
    let not = purse(&[add], &[add, take])
        .require_proved([RuleId::new("Purse", "NonNegative")])
        .run()
        .expect_err("required, and a command is left out");
    assert_eq!(
        not.message,
        [
            "Purse.NonNegative is required to be proved, and is only checked",
            "",
            "  ✓ Purse.NonNegative (invariant): checked, looked at 6 times",
            "      not proved: Take is a command of Purse that the proof does not cover: its prover left it out",
            "  6 sequences run",
        ]
        .join("\n")
    );
    // Matched by type, not by name: a command named `Take` of another type covers nothing.
    let report = purse(
        &[add, ("Take", TypeId::of::<Add>())],
        &[add, ("Take", TypeId::of::<Add>())],
    )
    .run()
    .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules[0].standing, Standing::Checked);
    // Every command covered: proved.
    let report = purse(&[add, take], &[take, add])
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules[0].standing, Standing::Proved);
}

#[test]
fn without_a_prover_nothing_is_proved() {
    let report = verify().run().unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(report.rules[0].standing, Standing::Checked);
    assert!(report.proofs.is_empty());
}

#[test]
fn two_provers_of_one_aggregate_fail() {
    let not = verify()
        .prove(stub(Verdict::Proved))
        .prove(stub(Verdict::Proved))
        .run()
        .expect_err("proved twice");
    assert_eq!(
        not.message,
        [
            "Count is proved by more than one prover: give Verify one for each aggregate",
            "",
            "  ✓ Count.NonNegative (invariant): proved, looked at 0 times",
            "  0 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn a_rule_the_prover_cannot_read_is_locked_by_name_and_says_so() {
    let file = std::env::temp_dir().join(format!("alchemy-unread-{}.lock", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let report = verify()
        .prove(Stub {
            meaning: Meaning::Unread("a symbolic Int formatted".into()),
            ..stub(Verdict::Proved)
        })
        .lock(&file)
        .lock_mode(LockMode::Check)
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let written = std::fs::read_to_string(&file).expect("the lock file is written");
    let _ = std::fs::remove_file(&file);
    assert_eq!(
        written,
        "# The rules Verify holds these models to. A rule taken out or made to say less fails it.\n# Change one on purpose: run the test once with UPDATE_VERIFY_LOCK=1, and commit this file.\n# An aggregate's rule is kept as what it means: solver formulas, one per shape of the state.\nversion 1\n\nmodel Counting\nrule Count.NonNegative invariant\nend\n"
    );
    assert_eq!(
        report.unread,
        vec!["Count.NonNegative: a symbolic Int formatted".to_string()]
    );
    assert_eq!(
        report.to_string(),
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\nLocked by name only, as the prover cannot read what they mean:\n  Count.NonNegative: a symbolic Int formatted\n  8 sequences run"
    );
}
