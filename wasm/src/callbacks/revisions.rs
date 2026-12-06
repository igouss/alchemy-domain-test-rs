//! A rewrite's `events`, and a compaction's `rollup` and `archive`.

use super::{envelope_of, snapshot, threw};
use crate::def::ModelDef;
use crate::js;
use crate::run_handle::RunHandle;
use crate::value::JsVal;
use alchemy_domain_test::aggregate::Envelope;
use alchemy_domain_test::dynamic::Fault;
use alchemy_domain_test::message::Defect;
use js_sys::{Array, Function, Reflect};
use wasm_bindgen::JsValue;

/// A rewrite's `events(event, input, envelope)`: the event to store in its
/// place, or `None` to remove it.
pub fn rewrite_event(
    def: &ModelDef,
    rewrite: usize,
    events: &Function,
    input: &JsVal,
    event: &JsVal,
    envelope: &Envelope<'_>,
) -> Result<Result<Option<JsVal>, Defect>, Fault> {
    let name = &def.rewrites[rewrite].name;
    let tag = event.tag().unwrap_or("an untagged event");
    let what = || format!("{name}.events({tag})");
    let args: Array = [event.to_js(), input.to_js(), envelope_of(envelope)?]
        .into_iter()
        .collect();
    match Reflect::apply(events, &JsValue::UNDEFINED, &args) {
        Err(error) => Err(threw(&format!("{} threw", what()), &error)),
        Ok(next) if next.is_null() => Ok(Ok(None)),
        // Upstream's `InvalidRewrite`: keeping an event is returning it.
        Ok(next) if next.is_undefined() => Ok(Err(Defect::new(format!(
            "DefinitionError: {name} returned nothing for {tag}: return the event to keep it, another event to replace it, or null to remove it"
        )))),
        Ok(next) => snapshot(&next, what).map(|next| Ok(Some(next))),
    }
}

/// A compaction's `rollup(state, {id, version})`: the roll-up's events.
pub fn rollup(
    def: &ModelDef,
    compaction: usize,
    state: &JsVal,
    id: &str,
    version: u64,
) -> Result<Vec<JsVal>, Fault> {
    let compaction = &def.compactions[compaction];
    let what = format!("{}.rollup", compaction.name);
    let version = js::int(version).map_err(js::fault)?;
    let context = js::object(&[("id", id.into()), ("version", version)]);
    let answer = compaction
        .rollup
        .call2(&JsValue::UNDEFINED, &state.to_js(), &context)
        .map_err(|error| threw(&format!("{what} threw"), &error))?;
    js::list(&answer, &what)
        .map_err(js::fault)?
        .iter()
        .map(|event| snapshot(event, || what.clone()))
        .collect()
}

/// A compaction's `archive({id, stream, events: [{event, envelope}]})`: what
/// keeps the events it replaces. A throw is its defect.
pub fn archive(
    def: &ModelDef,
    compaction: usize,
    run: &RunHandle,
    id: &str,
    stream: &str,
    events: &[(&JsVal, &Envelope<'_>)],
) -> Result<(), Defect> {
    let Some(archive) = &def.compactions[compaction].archive else {
        return Ok(());
    };
    let events = (events.iter())
        .map(|(event, envelope)| {
            Ok(js::object(&[
                ("event", event.to_js()),
                ("envelope", envelope_of(envelope)?),
            ]))
        })
        .collect::<Result<Array, Fault>>()
        .map_err(|fault| Defect::new(fault.message()))?;
    let batch = js::object(&[
        ("id", id.into()),
        ("stream", stream.into()),
        ("events", events.into()),
    ]);
    archive
        .call2(&JsValue::UNDEFINED, &batch, run.value())
        .map(|_| ())
        .map_err(|error| js::describe(&error).into())
}
