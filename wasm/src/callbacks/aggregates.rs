//! An aggregate's callbacks: `evolve`, `decide`, its invariants and `reply`.

use super::{envelope_of, services, snapshot, threw};
use crate::def::ModelDef;
use crate::js::{self, invalid};
use crate::telemetry;
use crate::value::JsVal;
use alchemy_domain_test::aggregate::{Cx, Envelope};
use alchemy_domain_test::dynamic::Fault;
use js_sys::Array;
use wasm_bindgen::JsValue;

/// An aggregate's `keyOf(command)`: the id of the instance the command is for.
pub fn target(
    def: &ModelDef,
    aggregate: usize,
    command: &str,
    payload: &JsVal,
) -> Result<String, Fault> {
    let def = &def.aggregates[aggregate];
    let what = format!("{}.keyOf({command})", def.name);
    let id = (def.key_of)
        .call1(&JsValue::UNDEFINED, &payload.to_js())
        .map_err(|error| threw(&format!("{what} threw"), &error))?;
    js::key(&id, &what).map_err(js::fault)
}

/// An aggregate's `evolve(state, event, envelope)`, the envelope as
/// `{id, stream, seq, at, commandId, correlationId}` (`at` in epoch milliseconds).
pub fn evolve(
    def: &ModelDef,
    aggregate: usize,
    state: &JsVal,
    event: &JsVal,
    envelope: &Envelope<'_>,
) -> Result<JsVal, Fault> {
    let def = &def.aggregates[aggregate];
    let what = || {
        format!(
            "{}.evolve({})",
            def.name,
            event.tag().unwrap_or("an untagged event")
        )
    };
    match def.evolve.call(
        event.tag(),
        &[state.to_js(), event.to_js(), envelope_of(envelope)?],
    ) {
        None => Err(js::fault(invalid(format!(
            "{}: no function evolves this event",
            what()
        )))),
        Some(Err(error)) => Err(threw(&format!("{} threw", what()), &error)),
        Some(Ok(next)) => snapshot(&next, what),
    }
}

/// An aggregate's `decide(state, command, {now, commandId, version, services, span})`: the
/// events it records, or its rejection. `span` is the decide span's context
/// (`undefined` when nothing records spans): where the handler's annotations go.
pub fn decide(
    def: &ModelDef,
    aggregate: usize,
    state: &JsVal,
    command: &str,
    payload: &JsVal,
    cx: &Cx<'_>,
) -> Result<Result<Vec<JsVal>, JsVal>, Fault> {
    let version = (cx.version()).map_or(Ok(JsValue::UNDEFINED), |version| js::int(version.get()));
    let context = js::object(&[
        ("now", js::int(cx.now().millis()).map_err(js::fault)?),
        ("commandId", cx.command_id().as_str().into()),
        ("version", version.map_err(js::fault)?),
        ("services", services(def, |key| cx.service(key))),
        ("span", telemetry::context_js(cx.span())),
    ]);
    let def = &def.aggregates[aggregate];
    let what = || format!("{}.decide({command})", def.name);
    let decided = match def
        .decide
        .call(Some(command), &[state.to_js(), payload.to_js(), context])
    {
        // Upstream dies with `UnhandledCommand`; a callback that cannot run faults here.
        None => {
            return Err(js::fault(invalid(format!(
                "DefinitionError: {} does not handle '{command}'",
                def.name
            ))));
        }
        Some(Err(error)) => return Err(threw(&format!("{} threw", what()), &error)),
        Some(Ok(decided)) => decided,
    };
    if Array::is_array(&decided) {
        return Array::from(&decided)
            .iter()
            .map(|event| snapshot(&event, what))
            .collect::<Result<_, _>>()
            .map(Ok);
    }
    if decided.is_undefined() || decided.is_null() {
        return Err(js::fault(invalid(format!(
            "{} answered with {}: answer with an array of events, or a rejection",
            what(),
            js::describe(&decided)
        ))));
    }
    snapshot(&decided, what).map(Err)
}

/// An aggregate's invariant at `rule` on a state: whether it holds.
pub fn invariant(
    def: &ModelDef,
    aggregate: usize,
    rule: usize,
    state: &JsVal,
) -> Result<bool, Fault> {
    let def = &def.aggregates[aggregate];
    let (name, holds) = &def.invariants[rule];
    holds
        .call1(&JsValue::UNDEFINED, &state.to_js())
        .map(|answer| answer.is_truthy())
        .map_err(|error| threw(&format!("{}.invariants.{name} threw", def.name), &error))
}

/// An aggregate's `reply(state, command, events)`: the state after the
/// command's events, and the events in the order recorded; `undefined`
/// without one for the command.
pub fn reply(
    def: &ModelDef,
    aggregate: usize,
    state: &JsVal,
    command: &str,
    payload: &JsVal,
    events: &[JsVal],
) -> Result<JsVal, Fault> {
    let def = &def.aggregates[aggregate];
    let what = || format!("{}.reply({command})", def.name);
    let Some(reply) = &def.reply else {
        return Ok(JsVal::undefined());
    };
    let events: Array = events.iter().map(JsVal::to_js).collect();
    match reply.call(
        Some(command),
        &[state.to_js(), payload.to_js(), events.into()],
    ) {
        None => Ok(JsVal::undefined()),
        Some(Err(error)) => Err(threw(&format!("{} threw", what()), &error)),
        Some(Ok(value)) => snapshot(&value, what),
    }
}
