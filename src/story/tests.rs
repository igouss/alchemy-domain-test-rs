//! A model built from specs alone, with no typed trait, driven through the
//! story's own step list: what a host that defines its model at run time
//! does.

use super::{
    Check, Config, Expected, ExpectedEvents, Halt, RustDialect, Sending, Step, StreamId, explore,
};
use crate::dynamic::{AggregateSpec, CommandSpec, Fault, Key, ModelSpec, Name, StreamRef, Val};
use crate::message::typed;
use crate::runtime::{Wiring, block_on};
use std::any::Any;
use std::rc::Rc;

/// A counter that adds what each `Add` carries, built from specs. Its
/// evolve fails with `fault`, when given one, as a host's callback that throws.
fn counters(fault: Option<Fault>) -> Config {
    let counter = AggregateSpec::new("Counter", Val::new(0_i64), move |state, event, _| {
        if let Some(fault) = &fault {
            return Err(fault.clone());
        }
        let by = *typed::<i64>(event, "an event")?;
        let total = *typed::<i64>(state, "a state")?;
        *state = Val::new(total + by);
        Ok(())
    })
    .command(CommandSpec::new(
        "Add",
        |_| Ok("c-1".to_string()),
        |_, command, _| Ok(Ok(vec![command.clone()])),
        |state, _| Ok(state.clone()),
    ));
    let model = ModelSpec::new("Counters")
        .aggregate(counter)
        .build()
        .expect("a model of specs builds");
    Config {
        model,
        wiring: Wiring::default(),
        instruments: crate::telemetry::Instruments::default(),
        dialect: Rc::new(RustDialect),
    }
}

/// Add 2 to the counter: it records 2, holds 2 and replies 2.
fn adding_two() -> Vec<Step> {
    let counter = || StreamId {
        stream: StreamRef::aggregate("Counter", "c-1"),
        key: Key::Named(Name::from("Counter")),
    };
    vec![
        Step::When {
            command: Sending {
                name: Name::from("Add"),
                key: Key::Named(Name::from("Add")),
                command: Val::new(2_i64),
            },
            command_id: None,
        },
        Step::Then {
            stream: counter(),
            events: Rc::new(ExpectedEvents(vec![Expected::Event(Val::new(2_i64))])),
        },
        Step::Replied {
            reply: Val::new(2_i64),
        },
        Step::State {
            stream: counter(),
            check: Check::equals(Val::new(2_i64)),
        },
    ]
}

#[test]
fn a_model_of_specs_runs_through_the_step_list() {
    let outcome = block_on(explore(&counters(None), &adding_two()));
    if let Err(halt) = outcome {
        panic!("the story fails: {}", halt.failure());
    }
}

#[test]
fn a_failing_evolve_halts_the_run_with_its_fault() {
    let payload: Rc<dyn Any> = Rc::new("the host's error");
    let thrown = Fault::new("evolve threw").with_payload(payload.clone());
    let outcome = block_on(explore(&counters(Some(thrown)), &adding_two()));
    let Err(Halt::Faulted(fault)) = outcome else {
        panic!("the run is not halted by the fault");
    };
    assert_eq!(fault.message(), "evolve threw");
    assert!(
        fault
            .payload()
            .is_some_and(|given| Rc::ptr_eq(given, &payload))
    );
    assert_eq!(
        Halt::Faulted(fault).failure().to_string(),
        "a host callback failed: evolve threw"
    );
}
