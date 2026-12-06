//! An aggregate's spec, with a command spec per command it takes.

use crate::callbacks;
use crate::def::{ModelDef, Route};
use crate::value::{JsCommand, command_of, js_of};
use alchemy_domain_test::aggregate::{Cx, Envelope};
use alchemy_domain_test::dynamic::{AggregateSpec, CommandSpec, Fault, Val};
use std::rc::Rc;

pub(super) fn aggregate(def: &Rc<ModelDef>, a: usize) -> AggregateSpec {
    let aggregate = &def.aggregates[a];
    let evolve = {
        let def = def.clone();
        move |state: &mut Val, event: &Val, envelope: &Envelope<'_>| {
            let next = callbacks::evolve(
                &def,
                a,
                js_of(state, "a state")?,
                js_of(event, "an event")?,
                envelope,
            )?;
            *state = Val::new(next);
            Ok(())
        }
    };
    let mut spec = AggregateSpec::new(
        aggregate.name.clone(),
        Val::new(aggregate.initial.clone()),
        evolve,
    );
    for (rule, (name, _)) in aggregate.invariants.iter().enumerate() {
        let def = def.clone();
        spec = spec.invariant(name.clone(), move |state: &Val| {
            callbacks::invariant(&def, a, rule, js_of(state, "a state")?)
        });
    }
    if let Some(tags) = &aggregate.events {
        spec = spec.events(tags.clone());
    }
    for listed in &aggregate.commands {
        let mut command = command(def, a, &listed.name);
        if let Some(events) = &listed.events {
            command = command.events(events.clone());
        }
        if let Some(rejects) = &listed.rejects {
            command = command.rejects(rejects.clone());
        }
        spec = spec.command(command);
    }
    spec
}

/// The instance a command of an aggregate is for, as its `keyOf` said.
fn target(command: &JsCommand) -> Result<String, Fault> {
    match &command.route {
        Route::Aggregate(id) => Ok(id.clone()),
        Route::Decision(..) => Err(Fault::new(format!(
            "the command {} is a decision's, not an aggregate's",
            command.name
        ))),
    }
}

fn command(def: &Rc<ModelDef>, a: usize, name: &str) -> CommandSpec {
    let decide = {
        let def = def.clone();
        move |state: &Val, command: &Val, cx: &Cx<'_>| {
            let command = command_of(command)?;
            let decided = callbacks::decide(
                &def,
                a,
                js_of(state, "a state")?,
                &command.name,
                &command.payload,
                cx,
            )?;
            Ok(decided
                .map(|events| events.into_iter().map(Val::new).collect())
                .map_err(Val::new))
        }
    };
    let reply = {
        let def = def.clone();
        move |state: &Val, events: &[Val], command: &Val| {
            let command = command_of(command)?;
            let events = (events.iter())
                .map(|event| js_of(event, "an event").cloned())
                .collect::<Result<Vec<_>, Fault>>()?;
            callbacks::reply(
                &def,
                a,
                js_of(state, "a state")?,
                &command.name,
                &command.payload,
                &events,
            )
            .map(Val::new)
        }
    };
    CommandSpec::new(
        name.to_string(),
        |command: &Val| target(command_of(command)?),
        decide,
        reply,
    )
}
