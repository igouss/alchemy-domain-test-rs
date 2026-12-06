//! Lock files: a rule kept as what it means. A rewrite that means the same,
//! or more, passes; one that allows a state the locked rule refused fails,
//! unless it is relocked on purpose.

#![expect(
    clippy::nonminimal_bool,
    reason = "`rewritten` says the same as `locked` on purpose, the long way round"
)]

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{LockMode, NotVerified, Report};
use std::path::PathBuf;

/// One version of the gauge: the same names, other rules.
macro_rules! gauge {
    ($version:ident, $invariant:literal, |$s:ident| $holds:expr, $transition:literal, |$b:ident, $a:ident| $keeps:expr) => {
        mod $version {
            use alchemy_domain_prove::Prove;
            use alchemy_domain_test::prelude::*;

            #[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
            pub struct GaugeState {
                pub level: Int,
            }

            pub struct Gauge;
            impl Aggregate for Gauge {
                const NAME: &'static str = "Gauge";
                type State = GaugeState;
                type Event = Int;
                type Commands = Set;
                fn evolve(_: GaugeState, level: &Int, _: &Envelope<'_>) -> GaugeState {
                    GaugeState { level: *level }
                }
                fn invariants() -> Vec<Invariant<GaugeState>> {
                    vec![Invariant::new($invariant, |$s| $holds)]
                }
                fn transitions() -> Vec<Transition<GaugeState>> {
                    vec![Transition::new($transition, |$b, $a| $keeps)]
                }
            }

            #[derive(Clone, Debug, PartialEq, Symbolic, Message)]
            pub struct Set {
                pub to: Int,
            }
            impl Command for Set {
                const NAME: &'static str = "Set";
                type Rejection = &'static str;
                type Reply = ();
            }
            impl Handles<Set> for Gauge {
                fn target(_: &Set) -> String {
                    "g-1".to_string()
                }
                fn decide(s: &GaugeState, c: &Set, _: &Cx<'_>) -> Result<Vec<Int>, &'static str> {
                    if c.to < 20 || c.to > 100 || c.to < s.level {
                        return Err("out of range");
                    }
                    Ok(vec![c.to])
                }
                fn reply(_: &GaugeState, _: &Set) {}
            }

            pub fn verify(
                lock: &std::path::Path,
                mode: alchemy_domain_test::verify::LockMode,
            ) -> Verify {
                let model = Model::builder("Gauges")
                    .aggregate::<Gauge>()
                    .build()
                    .unwrap();
                Verify::new(&Story::new(model))
                    .commands([act(Set { to: 50.into() })])
                    .walks(2, 3)
                    .prove(Prove::<Gauge>::new())
                    .lock(lock)
                    .lock_mode(mode)
            }
        }
    };
}

gauge!(
    locked,
    "NonNegative",
    |s| s.level >= 0,
    "NeverDown",
    |b, a| a.level >= b.level
);
gauge!(
    rewritten,
    "NonNegative",
    |s| !(s.level < 0),
    "NeverDown",
    |b, a| !(a.level < b.level)
);
gauge!(
    stronger,
    "NonNegative",
    |s| s.level >= 10,
    "NeverDown",
    |b, a| a.level >= b.level
);
gauge!(
    weaker,
    "NonNegative",
    |s| s.level >= -5,
    "NeverDown",
    |b, a| a.level >= b.level - 1
);
gauge!(
    renamed,
    "AtLeastZero",
    |s| s.level >= 0,
    "NeverDown",
    |b, a| a.level >= b.level
);

fn lock_file(name: &str) -> PathBuf {
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.lock"));
    let _ = std::fs::remove_file(&file);
    file
}

fn passes(result: Result<Report, NotVerified>) -> Report {
    result.unwrap_or_else(|not| panic!("{not}"))
}

#[test]
fn a_new_lock_keeps_each_rule_as_what_it_means() {
    let file = lock_file("new");
    passes(locked::verify(&file, LockMode::Check).run());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("model Gauges"), "{text}");
    assert!(text.contains("rule Gauge.NonNegative invariant"), "{text}");
    assert!(text.contains("rule Gauge.NeverDown transition"), "{text}");
    assert!(text.contains("var int state.level"), "{text}");
    assert!(text.contains("var int before.level"), "{text}");
    // Unchanged: it passes, and the file stays as it is.
    passes(locked::verify(&file, LockMode::Check).run());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn a_rewrite_that_means_the_same_or_more_passes() {
    let file = lock_file("same");
    passes(locked::verify(&file, LockMode::Check).run());
    let before = std::fs::read_to_string(&file).unwrap();
    passes(rewritten::verify(&file, LockMode::Check).run());
    passes(stronger::verify(&file, LockMode::Check).run());
    // A rule that says more is kept as it is now.
    let after = std::fs::read_to_string(&file).unwrap();
    assert_ne!(before, after);
    let not = locked::verify(&file, LockMode::Check)
        .run()
        .expect_err("back to >= 0 from >= 10 says less");
    assert!(
        not.message.contains(
            "Gauge.NonNegative says less than the rule locked in same.lock: GaugeState { level:"
        ),
        "{not}"
    );
}

#[test]
fn a_weaker_rule_fails_with_a_state_it_lets_through() {
    let file = lock_file("weaker");
    passes(locked::verify(&file, LockMode::Check).run());
    let not = weaker::verify(&file, LockMode::Check)
        .run()
        .expect_err("a weaker rule fails");
    let message = &not.message;
    assert!(
        message.contains(
            "Gauge.NonNegative says less than the rule locked in weaker.lock: GaugeState { level: -"
        ),
        "{message}"
    );
    assert!(
        message.contains("passes it now, and the locked rule refuses it"),
        "{message}"
    );
    assert!(
        message.contains(
            "Gauge.NeverDown says less than the rule locked in weaker.lock: GaugeState { level:"
        ),
        "{message}"
    );
    assert!(message.contains(" → GaugeState { level:"), "{message}");
    assert!(
        message.contains("run the test once with UPDATE_VERIFY_LOCK=1"),
        "{message}"
    );
    // The file still holds the rule as it was locked.
    let not = weaker::verify(&file, LockMode::Check)
        .run()
        .expect_err("still weaker");
    assert!(not.message.contains("says less"), "{not}");
}

#[test]
fn update_relocks_on_purpose() {
    let file = lock_file("update");
    passes(locked::verify(&file, LockMode::Check).run());
    let report = passes(weaker::verify(&file, LockMode::Update).run());
    assert!(
        report
            .relocked
            .iter()
            .any(|line| line.starts_with("Gauge.NonNegative says less")),
        "{report}"
    );
    assert!(
        report
            .to_string()
            .contains("Relocked with UPDATE_VERIFY_LOCK=1"),
        "{report}"
    );
    passes(weaker::verify(&file, LockMode::Check).run());
}

#[test]
fn a_rule_taken_out_fails() {
    let file = lock_file("renamed");
    passes(locked::verify(&file, LockMode::Check).run());
    let not = renamed::verify(&file, LockMode::Check)
        .run()
        .expect_err("NonNegative is gone");
    assert_eq!(
        not.message,
        [
            "Gauge.NonNegative is locked in renamed.lock, and is no longer a rule of Gauges",
            "to change a rule on purpose, run the test once with UPDATE_VERIFY_LOCK=1: it locks each rule as it is written, and says which",
            "",
            "  ✓ Gauge.AtLeastZero (invariant): proved, looked at 9 times",
            "  ✓ Gauge.NeverDown (transition): proved, looked at 9 times",
            "  4 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn under_ci_nothing_is_written_and_a_rule_not_locked_fails() {
    let file = lock_file("ci");
    let not = locked::verify(&file, LockMode::Ci)
        .run()
        .expect_err("nothing is locked yet");
    assert_eq!(
        not.message,
        [
            "Gauge.NeverDown is not in ci.lock: run the test outside CI, and commit the file it writes",
            "Gauge.NonNegative is not in ci.lock: run the test outside CI, and commit the file it writes",
            "",
            "  ✓ Gauge.NonNegative (invariant): proved, looked at 9 times",
            "  ✓ Gauge.NeverDown (transition): proved, looked at 9 times",
            "  4 sequences run",
        ]
        .join("\n")
    );
    assert!(!file.exists());
}

#[test]
fn a_file_that_is_not_a_lock_file_fails() {
    let file = lock_file("garbage");
    std::fs::write(&file, "this is not a lock file\n").unwrap();
    let not = locked::verify(&file, LockMode::Check)
        .run()
        .expect_err("not a lock file");
    assert_eq!(
        not.message,
        format!(
            "{} is not a lock file: line 1: \"this is not a lock file\" is not a line of a lock file\n\n  ✓ Gauge.NonNegative (invariant): proved, looked at 9 times\n  ✓ Gauge.NeverDown (transition): proved, looked at 9 times\n  4 sequences run",
            file.display()
        )
    );
}

/// Rules of a model with no prover are kept by name.
#[test]
fn a_rule_no_prover_reads_is_kept_by_name() {
    let file = lock_file("names");
    let model = || {
        Model::builder("Gauges")
            .aggregate::<locked::Gauge>()
            .build()
            .unwrap()
    };
    let verify = |file: &PathBuf| {
        Verify::new(&Story::new(model()))
            .commands([act(locked::Set { to: 50.into() })])
            .walks(2, 3)
            .lock(file)
            .lock_mode(LockMode::Check)
    };
    passes(verify(&file).run());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("rule Gauge.NonNegative invariant\nend"),
        "{text}"
    );
    // With a prover, the rule gains its meaning.
    passes(locked::verify(&file, LockMode::Check).run());
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("var int state.level")
    );
    // Without one again, it cannot be compared, and says so.
    let not = verify(&file).run().expect_err("no prover reads it");
    assert_eq!(
        not.message,
        [
            "Gauge.NeverDown is locked in names.lock with what it means, and no prover reads it now: give Verify the aggregate's prover to compare it",
            "Gauge.NonNegative is locked in names.lock with what it means, and no prover reads it now: give Verify the aggregate's prover to compare it",
            "to change a rule on purpose, run the test once with UPDATE_VERIFY_LOCK=1: it locks each rule as it is written, and says which",
            "",
            "  ✓ Gauge.NonNegative (invariant): checked, looked at 9 times",
            "  ✓ Gauge.NeverDown (transition): checked, looked at 9 times",
            "  4 sequences run",
        ]
        .join("\n")
    );
}
