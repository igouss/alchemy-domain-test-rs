//! `Verify` over a model defined at run time: it holds every commit to the
//! rules, which a story does not, a command that records an event its
//! aggregate does not declare is not defined, a story of what broke ends
//! with the command whose sending did, and a relation is held true of every
//! choice of its instances.

use crate::dynamic::{AggregateSpec, CommandSpec, DynScenario, Fault, ModelSpec};
use crate::prelude::*;
use crate::verify::*;

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Bump(i64);

/// A counter built from specs whose invariant throws on every state, as a
/// host's callback that fails: `Bump` records itself.
fn throwing() -> Story {
    let counter = AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(()))
        .invariant("Throws", |_| Err(Fault::new("invariant threw")))
        .command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, command, _| Ok(Exit::Success(vec![command.clone()])),
            |state, _, _| Ok(state.clone()),
        ));
    let model = ModelSpec::new("Throwing")
        .aggregate(counter)
        .build()
        .expect("a model of specs builds");
    Story::new(model)
}

#[test]
fn verify_holds_every_commit_to_the_rules_and_a_story_does_not() {
    let story = throwing();
    // A story never calls the invariant on a commit (upstream's calls it
    // only for a rewrite): it runs to its end.
    DynScenario::new()
        .when(Val::new(Bump(1)))
        .then(
            &crate::dynamic::StreamRef::aggregate("Counter", "c-1"),
            [Val::new(Bump(1))],
        )
        .outcome(&story)
        .unwrap_or_else(|halt| panic!("{halt:?}"));
    // Verify calls it after every commit, and its fault halts the run.
    let not = Verify::new(&story)
        .commands([Action {
            sending: Sending::named(Val::new(Bump(1))),
            at: None,
        }])
        .walks(0, 0)
        .run()
        .expect_err("the invariant faults");
    assert_eq!(
        not.message,
        [
            "the model settles is broken: a host callback failed: invariant threw",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Bump(1))",
            "",
            "  ? Counter.Throws (invariant): unseen, looked at 0 times",
            "  1 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn a_command_that_records_an_undeclared_event_is_not_defined() {
    // `Bump` records itself, and `Counter` declares only `Added`.
    let counter = AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(()))
        .events(["Added"])
        .command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, command, _| Ok(Exit::Success(vec![command.clone()])),
            |state, _, _| Ok(state.clone()),
        ));
    let model = ModelSpec::new("Undeclared")
        .aggregate(counter)
        .build()
        .expect("a model of specs builds");
    let not = Verify::new(&Story::new(model))
        .commands([Action {
            sending: Sending::named(Val::new(Bump(1))),
            at: None,
        }])
        .walks(0, 0)
        .run()
        .expect_err("the command records an event its aggregate does not declare");
    assert_eq!(
        not.message,
        [
            "every command is defined is broken: DefinitionError: Counter does not declare event 'Bump'",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Bump(1))",
            "",
            "  1 sequences run",
        ]
        .join("\n")
    );
}

#[test]
fn a_decide_that_faults_ends_the_story_with_the_command_it_was_deciding() {
    let counter =
        AggregateSpec::new("Counter", Val::new(0_i64), |_, _, _| Ok(())).command(CommandSpec::new(
            "Bump",
            |_| Ok("c-1".to_string()),
            |_, _, _| Err(Fault::new("decide threw")),
            |state, _, _| Ok(state.clone()),
        ));
    let model = ModelSpec::new("Faulting")
        .aggregate(counter)
        .build()
        .expect("a model of specs builds");
    let not = Verify::new(&Story::new(model))
        .commands([Action {
            sending: Sending::named(Val::new(Bump(1))),
            at: None,
        }])
        .walks(0, 0)
        .run()
        .expect_err("deciding faults");
    assert_eq!(
        not.message,
        [
            "the model settles is broken: a host callback failed: decide threw",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Bump(1))",
            "",
            "  1 sequences run",
        ]
        .join("\n")
    );
}

/// Counters a `Bump(n)` makes, one per `n` (`c-n`), each holding `n`'s parity.
fn parities() -> AggregateSpec {
    let bump = |command: &Val| {
        (command.downcast_ref::<Bump>())
            .map(|Bump(n)| *n)
            .ok_or_else(|| Fault::new("not a Bump"))
    };
    AggregateSpec::new("Counter", Val::new(0_i64), move |state, event, _| {
        *state = Val::new(bump(event)? % 2);
        Ok(())
    })
    .command(CommandSpec::new(
        "Bump",
        move |command| Ok(format!("c-{}", bump(command)?)),
        |_, command, _| Ok(Exit::Success(vec![command.clone()])),
        |state, _, _| Ok(state.clone()),
    ))
}

fn bumps(numbers: &[i64]) -> Vec<Action> {
    (numbers.iter())
        .map(|n| Action {
            sending: Sending::named(Val::new(Bump(*n))),
            at: None,
        })
        .collect()
}

#[test]
fn a_relation_over_one_aggregate_twice_is_given_two_instances() {
    // No two counters hold the same parity: a counter and itself would.
    let model = ModelSpec::new("Parities")
        .aggregate(parities())
        .relation("NoTwoAlike", ["Counter", "Counter"], |chosen| {
            chosen[0].state.downcast_ref::<i64>() != chosen[1].state.downcast_ref::<i64>()
        })
        .build()
        .expect("a model of specs builds");
    let story = Story::new(model);
    let report = Verify::new(&story)
        .commands(bumps(&[1, 2]))
        .walks(0, 0)
        .run()
        .expect("an odd and an even counter differ");
    assert_eq!(report.rules[0].kind, RuleKind::Relation);
    assert_eq!(report.rules[0].standing, Standing::Checked);
    let not = Verify::new(&story)
        .commands(bumps(&[1, 3]))
        .walks(0, 0)
        .run()
        .expect_err("two odd counters are alike");
    assert_eq!(
        not.message,
        [
            "Parities.NoTwoAlike (relation) is broken: it does not hold with nothing left to react",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Bump(1))",
            "        .when(Bump(3))",
            "",
            "  ✗ Parities.NoTwoAlike (relation): broken, looked at 10 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  6 sequences run",
        ]
        .join("\n")
    );
}
