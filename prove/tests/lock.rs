//! Lock files: a rule kept as what it means. A rewrite that means the same,
//! or more, passes; one that allows a state the locked rule refused fails,
//! unless it is relocked on purpose.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{LockMode, NotVerified, Report};
use std::path::PathBuf;

/// One version of the gauge: the same names, other rules. `Set` declares
/// who sets it (`Operator`), which a rule may read.
macro_rules! gauge {
    ($version:ident, $invariant:literal, |$s:ident| $holds:expr, $transition:literal, |$step:ident| $keeps:expr) => {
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
                fn transitions() -> Vec<Transition<Self>> {
                    vec![Transition::new($transition, |$step| $keeps)]
                }
            }

            #[derive(Clone, Debug, PartialEq, Symbolic, Message)]
            pub struct Set {
                pub to: Int,
            }

            #[derive(Clone, Debug, PartialEq, Symbolic, Message)]
            pub struct Operator {
                pub admin: bool,
            }
            impl RequestContext for Operator {}
            impl Command for Set {
                const NAME: &'static str = "Set";
                type Rejection = &'static str;
                type Reply = ();
                type Context = Operator;
            }
            impl Handles<Set> for Gauge {
                fn target(_: &Set) -> String {
                    "g-1".to_string()
                }
                fn decide(
                    s: &GaugeState,
                    c: &Set,
                    _: &Cx<'_, Operator>,
                ) -> Result<Vec<Int>, &'static str> {
                    if c.to < 20 || c.to > 100 || c.to < s.level {
                        return Err("out of range");
                    }
                    Ok(vec![c.to])
                }
                fn reply(_: &GaugeState, _: &Set) {}
            }

            #[story]
            pub fn verify(
                lock: &std::path::Path,
                mode: alchemy_domain_test::verify::LockMode,
            ) -> Verify {
                let model = Model::builder("Gauges").aggregate(Gauge).build().unwrap();
                Verify::new(&InMemory::new(model))
                    .commands([act(Set { to: 50 })])
                    .provide(Operator { admin: false })
                    .walks(2, 3)
                    .prove(Prove::new(Gauge))
                    .lock(lock)
                    .lock_mode(mode)
            }
        }
    };
}

gauge!(locked, "NonNegative", |s| s.level >= 0, "NeverDown", |step| step.after().level
    >= step.before().level);
gauge!(rewritten, "NonNegative", |s| s.level > -1, "NeverDown", |step| {
    let fell = step.after().level < step.before().level;
    !fell
});
gauge!(stronger, "NonNegative", |s| s.level >= 10, "NeverDown", |step| step.after().level
    >= step.before().level);
gauge!(weaker, "NonNegative", |s| s.level >= -5, "NeverDown", |step| step.after().level
    >= step.before().level - 1);
gauge!(renamed, "AtLeastZero", |s| s.level >= 0, "NeverDown", |step| step.after().level
    >= step.before().level);
gauge!(guarded, "NonNegative", |s| s.level >= 0, "NeverDown", |step| step
    .command::<Set>()
    .is_none_or(|set| set.to >= step.before().level
        || step.get::<Operator>().is_some_and(|operator| operator.admin)));
gauge!(loosened, "NonNegative", |s| s.level >= 0, "NeverDown", |step| step
    .command::<Set>()
    .is_none_or(|set| set.to >= step.before().level || step.get::<Operator>().is_some()));
gauge!(recorded, "NonNegative", |s| s.level >= 0, "EndsAtTheLevelSet", |step| step
    .events()
    .last()
    .is_none_or(|level| step.after().level == *level));
gauge!(unpinned, "NonNegative", |s| s.level >= 0, "EndsAtTheLevelSet", |step| step
    .events()
    .last()
    .is_none_or(|level| step.after().level >= *level));

fn lock_file(name: &str) -> PathBuf {
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.lock"));
    let _ = std::fs::remove_file(&file);
    file
}

fn read(file: &PathBuf) -> String {
    std::fs::read_to_string(file).unwrap()
}

fn passes(result: Result<Report, NotVerified>) -> Report {
    result.unwrap_or_else(|not| panic!("{not}"))
}

/// The text with each level the solver picks for a counterexample read as
/// `_`, and those levels, in order.
fn picked(text: &str) -> (String, Vec<i64>) {
    picked_as(text, "level: ")
}

/// The text with each number after `field` read as `_`, and those numbers, in order.
fn picked_as(text: &str, field: &str) -> (String, Vec<i64>) {
    let mut parts = text.split(field);
    let mut shown = parts.next().unwrap_or_default().to_string();
    let mut levels = Vec::new();
    for part in parts {
        let end = part.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(part.len());
        levels.push(part[..end].parse().expect("a number"));
        shown.push_str(field);
        shown.push('_');
        shown.push_str(&part[end..]);
    }
    (shown, levels)
}

const HEADER: &str =
    "# The rules Verify holds these models to. A rule taken out or made to say less fails it.
# Change one on purpose: run the test once with UPDATE_VERIFY_LOCK=1, and commit this file.
# An aggregate's rule is kept as what it means: solver formulas, one per shape of the state.
version 1

model Gauges
";

/// The hint a lock check that fails gives.
const RELOCK: &str = "to change a rule on purpose, run the test once with UPDATE_VERIFY_LOCK=1: it locks each rule as it is written, and says which";

/// The gauge's report, its rules proved.
const PROVED: &str = "  ✓ Gauge.NonNegative (invariant): proved, looked at 9 times
  ✓ Gauge.NeverDown (transition): proved, looked at 9 times
  4 sequences run";

/// `locked`'s rules, as its lock file keeps them.
fn locked_rules() -> String {
    format!(
        "{HEADER}rule Gauge.NeverDown transition
  shape -
  var int after.level
  var int before.level
  holds (and (bvsle before.level after.level))
end
rule Gauge.NonNegative invariant
  shape -
  var int state.level
  holds (and (bvsle #x0000000000000000 state.level))
end
"
    )
}

#[test]
fn a_new_lock_keeps_each_rule_as_what_it_means() {
    let file = lock_file("new");
    passes(locked::verify(&file, LockMode::Check).run());
    assert_eq!(read(&file), locked_rules());
    passes(locked::verify(&file, LockMode::Check).run());
    assert_eq!(read(&file), locked_rules());
}

#[test]
fn a_rewrite_that_means_the_same_or_more_passes() {
    let file = lock_file("same");
    passes(locked::verify(&file, LockMode::Check).run());
    // Another formula, the same meaning: it passes, and is kept as it reads now.
    passes(rewritten::verify(&file, LockMode::Check).run());
    assert_eq!(
        read(&file),
        locked_rules()
            .replace("(bvsle before.level after.level)", "(not (bvslt after.level before.level))")
            .replace(
                "(bvsle #x0000000000000000 state.level)",
                "(bvslt #xffffffffffffffff state.level)"
            )
    );
    // A rule that says more is kept as it is now.
    passes(stronger::verify(&file, LockMode::Check).run());
    assert_eq!(read(&file), locked_rules().replace("#x0000000000000000", "#x000000000000000a"));
    let not = locked::verify(&file, LockMode::Check)
        .run()
        .expect_err("back to >= 0 from >= 10 says less");
    let (shown, levels) = picked(&not.message);
    assert_eq!(
        shown,
        [
            "Gauge.NonNegative says less than the rule locked in same.lock: GaugeState { level: _ } passes it now, and the locked rule refuses it",
            RELOCK,
            "",
            PROVED,
        ]
        .join("\n")
    );
    assert!(matches!(levels[..], [level] if (0..10).contains(&level)), "{levels:?}");
}

/// What `weaker` lets through and `locked` refuses, as `picked` reads it:
/// a step down by one, and a level from -5 to -1.
fn let_through(levels: &[i64]) -> bool {
    matches!(levels, [before, after, level] if *after == before - 1 && (-5..0).contains(level))
}

#[test]
fn a_weaker_rule_fails_with_a_state_it_lets_through() {
    let file = lock_file("weaker");
    passes(locked::verify(&file, LockMode::Check).run());
    let not = weaker::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(&not.message);
    assert_eq!(
        shown,
        [
            "Gauge.NeverDown says less than the rule locked in weaker.lock: GaugeState { level: _ } → GaugeState { level: _ } passes it now, and the locked rule refuses it",
            "Gauge.NonNegative says less than the rule locked in weaker.lock: GaugeState { level: _ } passes it now, and the locked rule refuses it",
            RELOCK,
            "",
            PROVED,
        ]
        .join("\n")
    );
    assert!(let_through(&levels), "{levels:?}");
    assert_eq!(read(&file), locked_rules());
    let again = weaker::verify(&file, LockMode::Check).run().expect_err("still weaker");
    assert_eq!(picked(&again.message).0, shown);
}

#[test]
fn update_relocks_on_purpose() {
    let file = lock_file("update");
    passes(locked::verify(&file, LockMode::Check).run());
    let report = passes(weaker::verify(&file, LockMode::Update).run());
    let (shown, levels) = picked(&report.to_string());
    assert_eq!(
        shown,
        [
            "  ✓ Gauge.NonNegative (invariant): proved, looked at 9 times",
            "  ✓ Gauge.NeverDown (transition): proved, looked at 9 times",
            "  Relocked with UPDATE_VERIFY_LOCK=1",
            "    ! Gauge.NeverDown says less than the rule locked in update.lock: GaugeState { level: _ } → GaugeState { level: _ } passes it now, and the locked rule refuses it",
            "    ! Gauge.NonNegative says less than the rule locked in update.lock: GaugeState { level: _ } passes it now, and the locked rule refuses it",
            "  4 sequences run",
        ]
        .join("\n")
    );
    assert!(let_through(&levels), "{levels:?}");
    passes(weaker::verify(&file, LockMode::Check).run());
}

#[test]
fn a_rule_taken_out_fails() {
    let file = lock_file("renamed");
    passes(locked::verify(&file, LockMode::Check).run());
    let not = renamed::verify(&file, LockMode::Check).run().expect_err("NonNegative is gone");
    assert_eq!(
        not.message,
        [
            "Gauge.NonNegative is locked in renamed.lock, and is no longer a rule of Gauges",
            RELOCK,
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
    let not = locked::verify(&file, LockMode::Ci).run().expect_err("nothing is locked yet");
    assert_eq!(
        not.message,
        [
            "Gauge.NeverDown is not in ci.lock: run the test outside CI, and commit the file it writes",
            "Gauge.NonNegative is not in ci.lock: run the test outside CI, and commit the file it writes",
            "",
            PROVED,
        ]
        .join("\n")
    );
    assert!(!file.exists());
}

#[test]
fn a_file_that_is_not_a_lock_file_fails() {
    let file = lock_file("garbage");
    std::fs::write(&file, "this is not a lock file\n").unwrap();
    let not = locked::verify(&file, LockMode::Check).run().expect_err("not a lock file");
    assert_eq!(
        not.message,
        format!(
            "{} is not a lock file: line 1: \"this is not a lock file\" is not a line of a lock file\n\n{PROVED}",
            file.display()
        )
    );
}

#[test]
#[story]
fn a_rule_no_prover_reads_is_kept_by_name() {
    let file = lock_file("names");
    let verify = |file: &PathBuf| {
        let model = Model::builder("Gauges").aggregate(locked::Gauge);
        Verify::new(&InMemory::new(model.build().unwrap()))
            .commands([act(locked::Set { to: 50 })])
            .provide(locked::Operator { admin: false })
            .walks(2, 3)
            .lock(file)
            .lock_mode(LockMode::Check)
    };
    passes(verify(&file).run());
    assert_eq!(
        read(&file),
        format!(
            "{HEADER}rule Gauge.NeverDown transition\nend\nrule Gauge.NonNegative invariant\nend\n"
        )
    );
    // With a prover, the rule gains its meaning.
    passes(locked::verify(&file, LockMode::Check).run());
    assert_eq!(read(&file), locked_rules());
    // Without one again, it cannot be compared, and says so.
    let not = verify(&file).run().expect_err("no prover reads it");
    assert_eq!(
        not.message,
        [
            "Gauge.NeverDown is locked in names.lock with what it means, and no prover reads it now: give Verify the aggregate's prover to compare it",
            "Gauge.NonNegative is locked in names.lock with what it means, and no prover reads it now: give Verify the aggregate's prover to compare it",
            RELOCK,
            "",
            "  ✓ Gauge.NonNegative (invariant): checked, looked at 9 times",
            "  ✓ Gauge.NeverDown (transition): checked, looked at 9 times",
            "  4 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn a_rule_over_the_command_and_its_sender_is_locked_with_what_it_reads() {
    let file = lock_file("sender");
    passes(guarded::verify(&file, LockMode::Check).run());
    // A shape for each answer the rule read: whether the command is a `Set`,
    // then whether the operator who sent it, as `Set` declares, is an admin.
    let locked = format!(
        "{HEADER}rule Gauge.NeverDown transition
  shape 0
  var int after.level
  var int before.level
  holds true
  shape 1
  var int after.level
  var int before.level
  var int command.to
  holds (and (bvsle before.level command.to))
  shape 1.0
  var int after.level
  var int before.level
  var int command.to
  holds false
  shape 1.1
  var int after.level
  var int before.level
  var int command.to
  holds (and (not (bvsle before.level command.to)))
end
rule Gauge.NonNegative invariant
  shape -
  var int state.level
  holds (and (bvsle #x0000000000000000 state.level))
end
"
    );
    assert_eq!(read(&file), locked);
    // Any operator may lower it now, not only an admin: a weaker rule fails.
    let not = loosened::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(&not.message);
    let (shown, to) = picked_as(&shown, "to: ");
    assert_eq!(
        shown,
        [
            "Gauge.NeverDown says less than the rule locked in sender.lock: GaugeState { level: _ } → GaugeState { level: _ } on Set { to: _ } with Operator { admin: false } passes it now, and the locked rule refuses it",
            RELOCK,
            "",
            PROVED,
        ]
        .join("\n")
    );
    assert!(matches!((&levels[..], &to[..]), ([before, _], [to]) if to < before), "{not}");
    assert_eq!(read(&file), locked);
}

#[test]
fn a_rule_over_the_events_is_locked_with_what_decide_records() {
    let file = lock_file("events");
    passes(recorded::verify(&file, LockMode::Check).run());
    // The events are what `decide` records for a `Set` from `before`, at any
    // time, under any id and version, sent by any operator: one shape for an
    // admin and one for not, as `decide` may read who sent it.
    let shape = |key: &str| {
        format!(
            "  shape {key}
  var int after.level
  var int before.level
  var int command.to
  var str commandId
  var int now
  var int version
  holds (and (bvsle #x0000000000000000 now) (bvsle now #x000003bb2cc3d800) (bvsle #x0000000000000000 version) (not (bvslt command.to #x0000000000000014)) (not (bvslt #x0000000000000064 command.to)) (not (bvslt command.to before.level)) (= after.level command.to))
"
        )
    };
    let locked = format!(
        "{HEADER}rule Gauge.EndsAtTheLevelSet transition
{}{}end
rule Gauge.NonNegative invariant
  shape -
  var int state.level
  holds (and (bvsle #x0000000000000000 state.level))
end
",
        shape("0"),
        shape("1")
    );
    assert_eq!(read(&file), locked);
    // The level after may be past the one set now: a weaker rule fails.
    let not = unpinned::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(&not.message);
    let (shown, to) = picked_as(&shown, "to: ");
    let (shown, recorded) = picked_as(&shown, "recording [");
    assert_eq!(
        shown,
        [
            "Gauge.EndsAtTheLevelSet says less than the rule locked in events.lock: GaugeState { level: _ } → GaugeState { level: _ } on Set { to: _ } recording [_] with Operator { admin: false } passes it now, and the locked rule refuses it",
            RELOCK,
            "",
            "  ✓ Gauge.NonNegative (invariant): proved, looked at 9 times",
            "  ✓ Gauge.EndsAtTheLevelSet (transition): proved, looked at 9 times",
            "  4 sequences run",
        ]
        .join("\n")
    );
    assert!(
        matches!((&levels[..], &to[..], &recorded[..]), ([before, after], [to], [set]) if set == to && before <= to && to < after),
        "{not}"
    );
    assert_eq!(read(&file), locked);
}
