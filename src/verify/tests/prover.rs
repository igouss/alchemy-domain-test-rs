//! `Verify` with a prover, without a solver: a stub stands in for one.

use super::counting::{Add, Count};
use crate::block::Name;
use crate::dynamic::Key;
use crate::prove::{CommandProof, Death, Fits, Proof, ProofKind, Row, RuleProof, Verdict};
use crate::snapshot::assert_snapshot;
use crate::verify::proving::{Comparison, Meaning, Proven, Prover};
use crate::verify::*;
use crate::{InMemory, Model, Verify, act};
use alchemy_domain_derive::story;
use std::any::TypeId;
use std::time::Duration;

/// Says what it is told to, of its one command `Add`.
pub(super) struct Stub {
    aggregate: &'static str,
    ty: TypeId,
    verdict: Verdict,
    accepted: Option<bool>,
    dies: Option<Death>,
    meaning: Meaning,
}

impl Prover for Stub {
    fn aggregate(&self) -> Key {
        Key::of_spec(&Name::of_static(self.aggregate), Some(self.ty))
    }
    fn prove(&self) -> Proven {
        let row =
            |verdict: Verdict| Row { command: "Add", paths: 1, verdict, elapsed: Duration::ZERO };
        let proof = Proof {
            aggregate: self.aggregate,
            ty: self.ty,
            commands: vec![CommandProof {
                command: "Add",
                paths: 1,
                accepted: self.accepted,
                dies: self.dies.clone(),
                not_translated: None,
                incomplete: None,
                elapsed: Duration::ZERO,
            }],
            fits: Fits { initial: true, commands: vec![row(Verdict::Proved)] },
            rules: vec![RuleProof {
                name: "NonNegative",
                kind: ProofKind::Invariant { initially: true },
                commands: vec![row(self.verdict.clone())],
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

pub(super) fn verify() -> Verify {
    let model = InMemory::new(Model::builder("Counting").aggregate(Count).build().unwrap());
    Verify::new(&model).commands([act(Add(1)), act(Add(-1))]).walks(2, 3)
}

#[story]
pub(super) fn stub(verdict: Verdict) -> Stub {
    Stub {
        aggregate: "Count",
        ty: TypeId::of::<Count>(),
        verdict,
        accepted: Some(true),
        dies: None,
        meaning: Meaning::Read("shape 0".into()),
    }
}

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
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\n  8 sequences run, with each event delivered twice, each reaction also run behind the others that wait"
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

struct Elsewhere;

#[test]
fn a_command_never_accepted_and_a_proof_of_no_aggregate_fail() {
    let not = verify()
        .proved_by(Stub { accepted: Some(false), ..stub(Verdict::Proved) })
        .proved_by(Stub {
            aggregate: "Elsewhere",
            ty: TypeId::of::<Elsewhere>(),
            ..stub(Verdict::Proved)
        })
        .run()
        .expect_err("never accepted");
    assert_snapshot!("a_command_never_accepted_and_a_proof_of_no_aggregate_fail", not.message());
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
        "  ✓ Count.NonNegative (invariant): proved, looked at 7 times\nLocked as written only, as the prover cannot read what they mean:\n  Count.NonNegative: a symbolic Int formatted\n  8 sequences run, with each event delivered twice, each reaction also run behind the others that wait"
    );
}
