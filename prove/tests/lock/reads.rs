//! What a lock reads of a rule: a rule no prover reads, the command and its
//! sender, the events `decide` records, and a rule the prover cannot read.

use super::{
    HEADER, PROVED, RELOCK, guarded, lock_file, locked, locked_rules, loosened, passes, picked,
    picked_as, read, recorded, unpinned,
};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::LockMode;
use std::path::PathBuf;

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
        read(&file).unwrap(),
        format!(
            "{HEADER}rule Gauge.NeverDown transition\nend\nrule Gauge.NonNegative invariant\nend\n"
        )
    );
    // With a prover, the rule gains its meaning.
    passes(locked::verify(&file, LockMode::Check).run());
    assert_eq!(read(&file).unwrap(), locked_rules());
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
    assert_eq!(read(&file).unwrap(), locked);
    // Any operator may lower it now, not only an admin: a weaker rule fails.
    let not = loosened::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(&not.message).unwrap();
    let (shown, to) = picked_as(&shown, "to: ").unwrap();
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
  shape -
  var int state.level
  holds (and (bvsle #x0000000000000000 state.level))
end
"
    );
    assert_eq!(read(&file).unwrap(), locked);
    // The level after may be past the one set now: a weaker rule fails.
    let not = unpinned::verify(&file, LockMode::Check).run().expect_err("a weaker rule fails");
    let (shown, levels) = picked(&not.message).unwrap();
    let (shown, to) = picked_as(&shown, "to: ").unwrap();
    let (shown, recorded) = picked_as(&shown, "recording [").unwrap();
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
    assert_eq!(read(&file).unwrap(), locked);
}

/// A readout no command reaches: it lists none, as an aggregate only a
/// decision records on does.
mod readout {
    use alchemy_domain_test::prelude::*;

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
            vec![Transition::new("ShowsTheLastLevel", |step| {
                step.events().last().is_none_or(|level| step.after().level == *level)
            })]
        }
    }
}

#[test]
#[story]
fn a_rule_over_the_events_of_an_aggregate_that_lists_no_commands_is_locked_by_name() {
    let file = lock_file("readout");
    let model = Model::builder("Gauges").aggregate(locked::Gauge).aggregate(readout::Readout);
    let report = passes(
        Verify::new(&InMemory::new(model.build().unwrap()))
            .commands([act(locked::Set { to: 50 })])
            .provide(locked::Operator { admin: false })
            .walks(2, 3)
            .prove(Prove::new(readout::Readout))
            .lock(&file)
            .lock_mode(LockMode::Check)
            .run(),
    );
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Gauge.NonNegative (invariant): checked, looked at 9 times",
            "  ✓ Gauge.NeverDown (transition): checked, looked at 9 times",
            "  ✓ Readout.ShowsTheLastLevel (transition): proved, looked at 0 times",
            "Locked by name only, as the prover cannot read what they mean:",
            "  Readout.ShowsTheLastLevel: the rule reads the events of a command Readout does not list",
            "  4 sequences run",
        ]
        .join("\n")
    );
    assert_eq!(
        read(&file).unwrap(),
        format!(
            "{HEADER}rule Gauge.NeverDown transition\nend\nrule Gauge.NonNegative invariant\nend\nrule Readout.ShowsTheLastLevel transition\nend\n"
        )
    );
}
