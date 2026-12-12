//! An aggregate's spec, with a command spec per command it takes.

use crate::callbacks;
use crate::def::ModelDef;
use crate::value::js_of;
use alchemy_domain_test::aggregate::{Cx, Envelope};
use alchemy_domain_test::dynamic::{AggregateSpec, CommandSpec, Fault, Name, Val};
use alchemy_domain_test::model::Written;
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
    let mut spec =
        AggregateSpec::new(aggregate.name.clone(), Val::new(aggregate.initial.clone()), evolve);
    for (rule, (name, holds)) in aggregate.invariants.iter().enumerate() {
        let def = def.clone();
        let written = Written::new(String::from(holds.to_string()), move |state: &Val| {
            callbacks::invariant(&def, a, rule, js_of(state, "a state")?)
        });
        spec = spec.invariant(name.clone(), written);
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

fn command(def: &Rc<ModelDef>, a: usize, name: &Name) -> CommandSpec {
    let target = {
        let def = def.clone();
        let name = name.clone();
        move |command: &Val| callbacks::target(&def, a, &name, js_of(command, "a command")?)
    };
    let decide = {
        let def = def.clone();
        let name = name.clone();
        move |state: &Val, command: &Val, cx: &Cx<'_>| {
            let decided = callbacks::decide(
                &def,
                a,
                js_of(state, "a state")?,
                &name,
                js_of(command, "a command")?,
                cx,
            )?;
            Ok(decided.map(|events| events.into_iter().map(Val::new).collect()).map_err(Val::new))
        }
    };
    let reply = {
        let def = def.clone();
        let name = name.clone();
        move |state: &Val, events: &[Val], command: &Val| {
            let events = (events.iter())
                .map(|event| js_of(event, "an event").cloned())
                .collect::<Result<Vec<_>, Fault>>()?;
            callbacks::reply(
                &def,
                a,
                js_of(state, "a state")?,
                &name,
                js_of(command, "a command")?,
                &events,
            )
            .map(Val::new)
        }
    };
    CommandSpec::new(name.clone(), target, decide, reply)
}
