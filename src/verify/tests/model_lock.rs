//! A model's own rule in a lock: kept as it is written, as upstream keeps it, so a changed one
//! fails against it.

use super::counting::{Add, Count};
use crate::model::{World, Written};
use crate::snapshot::assert_snapshot;
use crate::verify::*;
use crate::{InMemory, Model, Verify, act, rule};
use alchemy_domain_derive::story;
use std::path::Path;

/// A lock file of this run's, named `name`: a directory of its own keeps its name the same.
fn lock(name: &str) -> std::path::PathBuf {
    let file = std::env::temp_dir().join(format!("alchemy-{}", std::process::id())).join(name);
    let _ = std::fs::remove_file(&file);
    file
}

/// A rule of the counting model's.
type Rule = Written<fn(&World<'_>) -> bool>;

/// Verify a counting model held to `rule`, against the lock `file` in `mode`.
fn counting(rule: Rule, file: &Path, mode: LockMode) -> Result<Report, NotVerified> {
    let model = Model::builder("Counting").aggregate(Count).invariant("NoNegativeCount", rule);
    Verify::new(&InMemory::new(model.build().unwrap()))
        .commands([act(Add(1)), act(Add(-1))])
        .walks(2, 3)
        .lock(file)
        .lock_mode(mode)
        .run()
}

#[test]
fn a_model_rule_is_locked_as_it_is_written() {
    let file = lock("model-rule.lock");
    let written: Rule = rule!(|world| world.events(Count).all(|(_, value)| *value >= 0));
    let report = counting(written, &file, LockMode::Check).unwrap_or_else(|not| panic!("{not}"));
    let locked = std::fs::read_to_string(&file).expect("the lock file is written");
    let _ = std::fs::remove_file(&file);
    assert_eq!(report.rules()[1].kind(), RuleKind::ModelInvariant);
    assert_snapshot!("a_model_rule_is_locked_as_it_is_written", locked);
}

/// Upstream: Assure.test.ts "a model's lock keeps the rules of its aggregates and its own", its
/// `sometimes` changed in the lock: a model's rule is compared as text.
#[test]
#[story]
fn a_model_rule_whose_text_changed_fails_against_its_lock() {
    let file = lock("changed.lock");
    let first: Rule = rule!(|world| world.events(Count).all(|(_, value)| *value >= 0));
    counting(first, &file, LockMode::Check).unwrap_or_else(|not| panic!("{not}"));
    let changed: Rule = rule!(|world| world.events(Count).all(|(_, value)| *value >= -1));
    let not = counting(changed.clone(), &file, LockMode::Check).expect_err("the rule changed");
    assert_snapshot!("a_model_rule_whose_text_changed_fails_against_its_lock", not.message());
    let relocked =
        counting(changed.clone(), &file, LockMode::Update).unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(
        relocked.relocked(),
        [
            "Counting.NoNegativeCount changed from the rule locked in changed.lock: only an invariant or a transition of an aggregate is compared with the one it was"
        ]
    );
    counting(changed, &file, LockMode::Check).unwrap_or_else(|not| panic!("{not}"));
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_model_rule_a_formatter_changed_holds_against_its_lock() {
    let file = lock("reflowed.lock");
    let reflowed = "version 1\n\nmodel Counting\nrule Count.NonNegative invariant\n  |c|\n  c.value >= 0\nend\nrule Counting.NoNegativeCount model-invariant\n  |world| world\n      .events(Count)\n      .all(|(_, value)| *value >= 0,)\nend\n";
    std::fs::create_dir_all(file.parent().expect("a directory")).expect("the directory is made");
    std::fs::write(&file, reflowed).expect("the lock is written");
    let written: Rule = rule!(|world| world.events(Count).all(|(_, value)| *value >= 0));
    let report = counting(written, &file, LockMode::Ci);
    let _ = std::fs::remove_file(&file);
    report.unwrap_or_else(|not| panic!("{not}"));
}
