//! What a lock reads of a rule: a rule no prover reads, the command and its
//! sender, the events `decide` records, and a rule the prover cannot read.
//! A rule no prover reads is kept as it is written only, and its text changed
//! fails, as nothing compares the two.

use super::{
    HEADER, guarded, lock_file, locked, locked_rules, loosened, passes, picked, picked_as, read,
    recorded, unpinned,
};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::verify::LockMode;
use alchemy_domain_test::{DefinitionError, InMemory, Model, Verify, act, story};
use std::path::PathBuf;

/// The gauge verified without a prover.
#[story]
fn unproved(file: &PathBuf) -> Result<Verify, DefinitionError> {
    let model = Model::builder("Gauges").aggregate(locked::Gauge).build()?;
    Ok(Verify::new(&InMemory::new(model))
        .commands([act(locked::Set { to: 50 })])
        .provide(locked::Operator { admin: false })
        .walks(2, 3)
        .lock(file)
        .lock_mode(LockMode::Check))
}

/// `locked`'s rules as a lock keeps them with no prover: as they are written.
fn written_rules() -> String {
    format!(
        "{HEADER}rule Gauge.NeverDown transition\n  | step | step.after().level >= step.before().level\nend\nrule Gauge.NonNegative invariant\n  | s | s.level >= 0\nend\n"
    )
}

#[test]
fn a_rule_no_prover_reads_is_kept_as_written() {
    let file = lock_file("names");
    passes(unproved(&file).unwrap().run());
    assert_eq!(read(&file).unwrap(), written_rules());
    // With a prover, the rule gains its meaning.
    passes(locked::verify(&file, LockMode::Check).run());
    assert_eq!(read(&file).unwrap(), locked_rules());
    // Without one again, it cannot be compared, and says so.
    let not = unproved(&file).unwrap().run().expect_err("no prover reads it");
    assert_snapshot!("a_rule_no_prover_reads_is_kept_as_written", not.message());
}

/// A rule kept as written, whose text changed, is compared with nothing: it fails, whether no
/// prover reads it now or one does, which did not read it when it was locked. `Update` relocks it,
/// and a text a formatter changed holds.
#[test]
fn a_rule_kept_as_written_whose_text_changed_fails() {
    let file = lock_file("rewritten");
    let changed = written_rules().replace("s.level >= 0", "s.level >= 1");
    std::fs::write(&file, &changed).unwrap();
    let not = unproved(&file).unwrap().run().expect_err("the text changed");
    assert_snapshot!("a_rule_kept_as_written_whose_text_changed_fails", not.message());
    assert_eq!(read(&file).unwrap(), changed);
    let report = passes(unproved(&file).unwrap().lock_mode(LockMode::Update).run());
    assert_eq!(
        report.relocked(),
        [
            "Gauge.NonNegative changed from the rule locked in rewritten.lock, and only its text is locked, as no prover reads it: give Verify the aggregate's prover to compare it"
        ]
    );
    assert_eq!(read(&file).unwrap(), written_rules());
    std::fs::write(&file, &changed).unwrap();
    let not = locked::verify(&file, LockMode::Check).run().expect_err("the text changed");
    assert_snapshot!("a_rule_kept_as_written_whose_text_changed_fails_read_now", not.message());
    let reflowed = written_rules().replace("| s | s.level >= 0", "|s| s\n      .level\n      >= 0");
    std::fs::write(&file, &reflowed).unwrap();
    passes(unproved(&file).unwrap().lock_mode(LockMode::Ci).run());
}

#[test]
fn a_rule_over_the_command_and_its_sender_is_locked_with_what_it_reads() {
    let file = lock_file("sender");
    passes(guarded::verify(&file, LockMode::Check).run());
    // A shape for each answer the rule read: whether the command is a `Set`,
    // then whether the operator who sent it, as `Set` declares, is an admin.
    let locked = format!(
        "{HEADER}rule Gauge.NeverDown transition
  | step |
  step.command::<Set>().is_none_or(|set| set.to >= step.before().level ||
  step.get::<Operator>().is_some_and(|operator| operator.admin))
means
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
  | s | s.level >= 0
means
  shape -
  var int state.level
  holds (and (bvsle #x0000000000000000 state.level))
end
"
    );
    assert_eq!(read(&file).unwrap(), locked);
    // Any operator may lower it now, not only an admin: a weaker rule fails.
    let not = loosened::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(not.message()).unwrap();
    let (shown, to) = picked_as(&shown, "to: ").unwrap();
    assert_snapshot!("a_rule_over_the_command_and_its_sender_is_locked_with_what_it_reads", shown);
    assert!(matches!((&levels[..], &to[..]), ([before, _], [to]) if to < before), "{not}");
    assert_eq!(read(&file).unwrap(), locked);
}

#[test]
fn a_rule_over_the_events_is_locked_with_what_decide_records() {
    let file = lock_file("events");
    passes(recorded::verify(&file, LockMode::Check).run());
    // The events are what `decide` records for a `Set` from `before`, at any
    // time, under any id and version, sent by any operator: the shapes for an
    // admin and for not, as `decide` may read who sent it, mean the same, and
    // are written once.
    let locked = format!(
        "{HEADER}rule Gauge.EndsAtTheLevelSet transition
  | step | step.events().last().is_none_or(|level| step.after().level == *level)
means
  shape 0 1
  var int after.level
  var int before.level
  var int command.to
  var str commandId
  var int now
  var int version
  holds (and (bvsle #x0000000000000000 now) (bvsle now #x000003bb2cc3d800) (bvsle #x0000000000000000 version) (not (bvslt command.to #x0000000000000014)) (not (bvslt #x0000000000000064 command.to)) (not (bvslt command.to before.level)) (= after.level command.to))
end
rule Gauge.NonNegative invariant
  | s | s.level >= 0
means
  shape -
  var int state.level
  holds (and (bvsle #x0000000000000000 state.level))
end
"
    );
    assert_eq!(read(&file).unwrap(), locked);
    // The level after may be past the one set now: a weaker rule fails.
    let not = unpinned::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(not.message()).unwrap();
    let (shown, to) = picked_as(&shown, "to: ").unwrap();
    let (shown, recorded) = picked_as(&shown, "recording [").unwrap();
    assert_snapshot!("a_rule_over_the_events_is_locked_with_what_decide_records", shown);
    assert!(
        matches!((&levels[..], &to[..], &recorded[..]), ([before, after], [to], [set]) if set == to && before <= to && to < after),
        "{not}"
    );
    assert_eq!(read(&file).unwrap(), locked);
}

/// A readout no command reaches: it lists none, as an aggregate only a
/// decision records on does.
mod readout {
    use alchemy_domain_test::aggregate::Transition;
    use alchemy_domain_test::{Aggregate, Block, Envelope, Int, Message, Symbolic, rule};

    #[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
    pub(crate) struct Dial {
        pub(crate) level: Int,
    }

    #[derive(Block)]
    pub(crate) struct Readout;
    impl Aggregate for Readout {
        type State = Dial;
        type Event = Int;
        type Commands = ();
        fn evolve(_: Dial, level: &Int, _: &Envelope<'_>) -> Dial {
            Dial { level: *level }
        }
        fn transitions() -> Vec<Transition<Self>> {
            vec![Transition::new(
                "ShowsTheLastLevel",
                rule!(|step| {
                    step.events().last().is_none_or(|level| step.after().level == *level)
                }),
            )]
        }
    }
}

#[test]
#[story]
fn a_rule_over_the_events_of_an_aggregate_that_lists_no_commands_is_locked_as_written() {
    let file = lock_file("readout");
    let model = Model::builder("Gauges").aggregate(locked::Gauge).aggregate(readout::Readout);
    let model = InMemory::new(model.build().unwrap());
    let verify = || {
        Verify::new(&model)
            .commands([act(locked::Set { to: 50 })])
            .provide(locked::Operator { admin: false })
            .walks(2, 3)
            .prove(Prove::new(readout::Readout))
            .lock(&file)
            .lock_mode(LockMode::Check)
    };
    let report = passes(verify().run());
    assert_snapshot!(
        "a_rule_over_the_events_of_an_aggregate_that_lists_no_commands_is_locked_as_written",
        report.to_string()
    );
    let written = format!(
        "{}rule Readout.ShowsTheLastLevel transition\n  |step|\n  {{ step.events().last().is_none_or(|level| step.after().level == *level) }}\nend\n",
        written_rules()
    );
    assert_eq!(read(&file).unwrap(), written);
    // Its text changed, it fails: the prover cannot read it to compare the two.
    std::fs::write(&file, written.replace("== *level", "<= *level")).unwrap();
    let not = verify().run().expect_err("the text changed");
    assert_snapshot!(
        "a_rule_over_the_events_of_an_aggregate_that_lists_no_commands_is_locked_as_written_changed",
        not.message()
    );
}
