//! A decision's spec.

use crate::callbacks::{self, Answered, Deciding};
use crate::def::{DecisionKeys, ModelDef, Route};
use crate::value::{JsCommand, command_of, js_of};
use alchemy_domain_test::aggregate::Cx;
use alchemy_domain_test::dynamic::{DecisionSpec, Fault, ReadsVal, SlotVal, Val};
use std::rc::Rc;

/// The command a decision decides, as its callbacks see it.
fn deciding(command: &JsCommand) -> Result<Deciding<'_>, Fault> {
    match &command.route {
        Route::Decision(DecisionKeys { ids, many }) => Ok(Deciding {
            payload: &command.payload,
            keys: ids,
            many,
        }),
        Route::Aggregate(..) => Err(Fault::new(format!(
            "the command {} is an aggregate's, not a decision's",
            command.name
        ))),
    }
}

pub(super) fn decision(def: &Rc<ModelDef>, d: usize) -> DecisionSpec {
    let decision = &def.decisions[d];
    // Each instance the command involves, by its aggregate and id.
    let reads = {
        let def = def.clone();
        move |command: &Val| {
            let reads = &def.decisions[d].reads;
            Ok(deciding(command_of(command)?)?
                .keys
                .iter()
                .map(|(read, id)| (def.aggregates[reads[*read].1].name.clone(), id.clone()))
                .collect())
        }
    };
    let decide = {
        let def = def.clone();
        move |recording: &mut ReadsVal, command: &Val, cx: &Cx<'_>| {
            let command = deciding(command_of(command)?)?;
            let reads = &def.decisions[d].reads;
            let read = command
                .keys
                .iter()
                .zip(recording.reads())
                .map(|((at, id), read)| {
                    Ok((
                        reads[*at].1,
                        id.clone(),
                        js_of(read.state(), "a state")?.clone(),
                        read.version(),
                    ))
                })
                .collect::<Result<Vec<_>, Fault>>()?;
            match callbacks::decide_across(&def, d, &command, &read, cx)? {
                Err(rejection) => Ok(Err(Val::new(rejection))),
                Ok(answered) => {
                    for answer in answered {
                        match answer {
                            Answered::On(at, event) => recording.record(at, Val::new(event))?,
                            Answered::Stray(returned) => recording.stray(returned),
                        }
                    }
                    Ok(Ok(()))
                }
            }
        }
    };
    let reply = {
        let def = def.clone();
        move |after: &[SlotVal], events: &[Val], command: &Val| {
            let command = deciding(command_of(command)?)?;
            let states = after
                .iter()
                .map(|read| js_of(read.state(), "a state").cloned())
                .collect::<Result<Vec<_>, Fault>>()?;
            let events = events
                .iter()
                .map(|event| js_of(event, "an event").cloned())
                .collect::<Result<Vec<_>, Fault>>()?;
            callbacks::decision_reply(&def, d, &command, &states, &events).map(Val::new)
        }
    };
    let mut spec = DecisionSpec::new(
        decision.name.clone(),
        decision.name.clone(),
        reads,
        decide,
        reply,
    );
    for (_, aggregate) in &decision.reads {
        spec = spec.reads_aggregate(def.aggregates[*aggregate].name.clone());
    }
    if let Some(events) = &decision.events {
        spec = spec.events(events.clone());
    }
    if let Some(rejects) = &decision.rejects {
        spec = spec.rejects(rejects.clone());
    }
    spec
}
