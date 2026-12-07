//! A model defined at run time: the invariants its aggregates declare are
//! enforced as a typed model's are.

use alchemy_domain_test::dynamic::{
    AggregateSpec, CommandSpec, DynScenario, Fault, Halt, ModelSpec, StreamRef, Val,
};
use alchemy_domain_test::host::{Host, SendError, SendOptions};
use alchemy_domain_test::prelude::*;

/// A number a `Bump` adds to a tally, and the `Bumped` it records.
#[derive(Clone, Debug, PartialEq, Message)]
struct Bump {
    n: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Bumped {
    n: i64,
}

fn number<T: 'static>(value: &Val, n: impl Fn(&T) -> i64) -> Result<i64, Fault> {
    value
        .downcast_ref::<T>()
        .map(n)
        .ok_or_else(|| Fault::new("not the value it should be"))
}

/// One tally, `Tally/t-1`, that never goes past ten.
fn tallies() -> Model {
    let tally = AggregateSpec::new("Tally", Val::new(0_i64), |state, event, _| {
        let total = number::<i64>(state, |total| *total)? + number::<Bumped>(event, |e| e.n)?;
        *state = Val::new(total);
        Ok(())
    })
    .invariant("AtMostTen", |state| {
        Ok(number::<i64>(state, |total| *total)? <= 10)
    })
    .command(CommandSpec::new(
        "Bump",
        |_| Ok("t-1".to_string()),
        |_, command, _| {
            let n = number::<Bump>(command, |bump| bump.n)?;
            Ok(Exit::Success(vec![Val::new(Bumped { n })]))
        },
        |state, _, _| Ok(state.clone()),
    ));
    ModelSpec::new("Tallies")
        .aggregate(tally)
        .build()
        .expect("the tallies are well defined")
}

fn tally() -> StreamRef {
    StreamRef::aggregate("Tally", "t-1")
}

#[test]
fn a_story_of_a_model_defined_at_run_time_enforces_its_invariants() {
    let bumping = || {
        DynScenario::new()
            .when(Val::new(Bump { n: 4 }))
            .then(&tally(), [Val::new(Bumped { n: 4 })])
            .when(Val::new(Bump { n: 7 }))
    };
    bumping()
        .then(&tally(), [Val::new(Bumped { n: 7 })])
        .outcome(&Story::new(tallies()))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
    match bumping().outcome(&Story::new(tallies()).enforce_invariants()) {
        Err(Halt::Failed(failure)) => assert_eq!(
            failure.reason(),
            "When: Bump would leave Tally/t-1 breaking its invariant 'AtMostTen'"
        ),
        other => panic!("expected the story to fail, got {other:?}"),
    }
}

#[test]
fn a_host_of_a_model_defined_at_run_time_enforces_its_invariants() {
    let host = Host::builder(tallies())
        .enforce_invariants()
        .build()
        .expect("the host builds");
    host.send_val(Val::new(Bump { n: 4 }), SendOptions::default())
        .expect("4 is at most ten");
    let Err(SendError::Defect(defect)) =
        host.send_val(Val::new(Bump { n: 7 }), SendOptions::default())
    else {
        panic!("the send is refused with a defect");
    };
    assert_eq!(
        defect.message(),
        "Bump would leave Tally/t-1 breaking its invariant 'AtMostTen'"
    );
    assert_eq!(host.version_on(&tally()).expect("a tally"), 1);
}
