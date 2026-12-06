//! A projection's callbacks: what it consumes, its keys, its handler and
//! its `rewrite` handler.

use super::keys::{Keyed, routed_keys};
use super::{envelope_of, snapshot, source_of, threw};
use crate::def::{ModelDef, SourceDef};
use crate::js;
use crate::run_handle::RunHandle;
use crate::value::JsVal;
use alchemy_domain_test::aggregate::Envelope;
use alchemy_domain_test::dynamic::{Fault, Name};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::view::To;
use js_sys::Function;
use wasm_bindgen::JsValue;

/// One input as a projection's handler gets it.
pub struct Projecting<'a> {
    pub source: SourceDef,
    pub id: &'a str,
    pub key: &'a str,
    pub route: Option<&'a str>,
    pub event: &'a JsVal,
    pub state: Option<&'a JsVal>,
    pub envelope: &'a Envelope<'a>,
    pub position: u64,
}

/// One input a rewrite changed, as a projection's `rewrite` handler gets it:
/// the event as the projection was given it (none: moved to this route), and
/// as it is now (none: no longer given on this route).
pub struct Revised<'a> {
    pub source: SourceDef,
    pub id: &'a str,
    pub key: &'a str,
    pub route: Option<&'a str>,
    pub before: Option<&'a JsVal>,
    pub after: Option<&'a JsVal>,
    pub state: Option<&'a JsVal>,
    pub envelope: &'a Envelope<'a>,
    pub position: u64,
}

/// The keys a projection's `keyOf` sends an input to, as a view's does.
pub fn projection_keys(
    def: &ModelDef,
    projection: usize,
    keyed: &Keyed<'_>,
) -> Result<Vec<To>, Fault> {
    let projection = &def.projections[projection];
    routed_keys(def, &projection.name, projection.key_of.as_ref(), keyed)
}

/// A projection's handler on one input: what it writes to its streams, in
/// order, or its defect.
pub fn project(
    def: &ModelDef,
    projection: usize,
    run: &RunHandle,
    input: &Projecting<'_>,
) -> Result<Result<Vec<Written>, Defect>, Fault> {
    let projection_def = &def.projections[projection];
    let what = format!(
        "{}.project({})",
        projection_def.name,
        input.event.tag().unwrap_or("an untagged event")
    );
    let given = js::object(&[
        ("key", input.key.into()),
        (
            "route",
            input.route.map_or(JsValue::UNDEFINED, JsValue::from),
        ),
        ("source", source_of(def, input.source, input.id)),
        ("event", input.event.to_js()),
        ("state", input.state.map_or(JsValue::NULL, JsVal::to_js)),
        ("envelope", envelope_of(input.envelope)?),
        ("position", js::int(input.position).map_err(js::fault)?),
    ]);
    let answer = match projection_def
        .project
        .call2(&JsValue::UNDEFINED, &given, run.value())
    {
        Ok(answer) => answer,
        Err(error) => return Ok(Err(js::describe(&error).into())),
    };
    written(def, &answer, &what).map(Ok)
}

/// One write of a projection's handler to a stream, the stream by its place
/// in the model's: `{stream, event}`, an entry appended for the input
/// (upstream's `Stream.append`), or `{stream, events}`, the events that take
/// the place of those appended for it (`Stream.rewrite`). Either handler
/// may answer either, as upstream's may call either.
pub enum Written {
    Append(Name, JsVal),
    Replace(Name, Vec<JsVal>),
}

/// What a handler answered: a list of writes, or nothing.
fn written(def: &ModelDef, answer: &JsValue, what: &str) -> Result<Vec<Written>, Fault> {
    if answer.is_undefined() || answer.is_null() {
        return Ok(Vec::new());
    }
    let mut writes = Vec::new();
    for entry in js::list(answer, what).map_err(js::fault)? {
        let stream = js::string(&js::get(&entry, "stream"), &format!("{what}'s stream"))
            .and_then(|stream| def.stream(&stream).map(|known| known.name.clone()))
            .map_err(js::fault)?;
        let events = js::get(&entry, "events");
        writes.push(if events.is_undefined() {
            Written::Append(
                stream,
                snapshot(&js::get(&entry, "event"), || what.to_string())?,
            )
        } else {
            let events = js::list(&events, &format!("{what}'s events")).map_err(js::fault)?;
            let taken = (events.iter())
                .map(|event| snapshot(event, || what.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            Written::Replace(stream, taken)
        });
    }
    Ok(writes)
}

/// A projection's `rewrite` handler in one run: none when it has none, or
/// when its `followsRewrites` says that run does not follow rewrites.
pub fn rewrite_of(
    def: &ModelDef,
    projection: usize,
    run: &RunHandle,
) -> Result<Option<Function>, Fault> {
    let projection_def = &def.projections[projection];
    let Some(rewrite) = &projection_def.rewrite else {
        return Ok(None);
    };
    let Some(follows) = &projection_def.follows_rewrites else {
        return Ok(Some(rewrite.clone()));
    };
    match follows.call1(&JsValue::UNDEFINED, run.value()) {
        Ok(answer) => Ok(answer.is_truthy().then(|| rewrite.clone())),
        Err(error) => Err(threw(
            &format!("{}.followsRewrites threw", projection_def.name),
            &error,
        )),
    }
}

/// A projection's `rewrite` handler on one input a rewrite changed: what it
/// writes to its streams, in order (most often the entries that take the
/// place of those it appended for that input), or its defect. The handler is given the input as
/// `project` is, with `before` and `after` (`undefined` where there is
/// none) in place of `event`.
pub fn project_rewrite(
    def: &ModelDef,
    projection: usize,
    rewrite: &Function,
    run: &RunHandle,
    input: &Revised<'_>,
) -> Result<Result<Vec<Written>, Defect>, Fault> {
    let projection_def = &def.projections[projection];
    let what = format!(
        "{}.rewrite({})",
        projection_def.name,
        input
            .after
            .or(input.before)
            .and_then(JsVal::tag)
            .unwrap_or("an untagged event")
    );
    let given = js::object(&[
        ("key", input.key.into()),
        (
            "route",
            input.route.map_or(JsValue::UNDEFINED, JsValue::from),
        ),
        ("source", source_of(def, input.source, input.id)),
        (
            "before",
            input.before.map_or(JsValue::UNDEFINED, JsVal::to_js),
        ),
        (
            "after",
            input.after.map_or(JsValue::UNDEFINED, JsVal::to_js),
        ),
        ("state", input.state.map_or(JsValue::NULL, JsVal::to_js)),
        ("envelope", envelope_of(input.envelope)?),
        ("position", js::int(input.position).map_err(js::fault)?),
    ]);
    let answer = match rewrite.call2(&JsValue::UNDEFINED, &given, run.value()) {
        Ok(answer) => answer,
        Err(error) => return Ok(Err(js::describe(&error).into())),
    };
    written(def, &answer, &what).map(Ok)
}
