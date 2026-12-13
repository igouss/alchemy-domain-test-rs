use super::keys::{Keyed, routed_keys};
use super::{envelope_of, snapshot, source_of, threw};
use crate::Defect;
use crate::Envelope;
use crate::block::{Name, StreamRef};
use crate::dynamic::Fault;
use crate::view::To;
use crate::wasm::def::ModelDef;
use crate::wasm::js::{self, invalid};
use crate::wasm::run_handle::RunHandle;
use crate::wasm::value::JsVal;
use js_sys::{Array, Function};
use wasm_bindgen::JsValue;

pub(crate) struct Projecting<'a> {
    pub source: &'a StreamRef,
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
pub(crate) struct Revised<'a> {
    pub source: &'a StreamRef,
    pub key: &'a str,
    pub route: Option<&'a str>,
    pub before: Option<&'a JsVal>,
    pub after: Option<&'a JsVal>,
    pub state: Option<&'a JsVal>,
    pub envelope: &'a Envelope<'a>,
    pub position: u64,
}

/// The keys a projection's `keyOf` sends an input to, as a view's does.
pub(crate) fn projection_keys(
    def: &ModelDef,
    projection: usize,
    keyed: &Keyed<'_>,
) -> Result<Vec<To>, Fault> {
    let projection = &def.projections[projection];
    routed_keys(&projection.name, projection.key_of.as_ref(), keyed)
}

/// A projection's handler on a run of inputs, in one call: what it writes to
/// its streams for each input, in order, or its defect.
pub(crate) fn project(
    def: &ModelDef,
    projection: usize,
    run: &RunHandle,
    inputs: &[Projecting<'_>],
) -> Result<Result<Vec<Vec<Written>>, Defect>, Fault> {
    let projection_def = &def.projections[projection];
    let mut given = Vec::with_capacity(inputs.len());
    for input in inputs {
        given.push(js::object(&[
            ("key", input.key.into()),
            ("route", input.route.map_or(JsValue::UNDEFINED, JsValue::from)),
            ("source", source_of(input.source)),
            ("event", input.event.to_js()),
            ("state", input.state.map_or(JsValue::NULL, JsVal::to_js)),
            ("envelope", envelope_of(input.envelope)?),
            ("position", js::int(input.position).map_err(js::fault)?),
        ]));
    }
    let tags = inputs.iter().map(|input| input.event.tag());
    hand_over(
        def,
        &projection_def.project,
        &format!("{}.project", projection_def.name),
        run,
        given,
        tags,
    )
}

/// One write of a projection's handler to a stream, the stream by its place
/// in the model's: `{stream, event}`, an entry appended for the input
/// (upstream's `Stream.append`), or `{stream, events}`, the events that take
/// the place of those appended for it (`Stream.rewrite`). Either handler
/// may answer either, as upstream's may call either.
pub(crate) enum Written {
    Append(Name, JsVal),
    Replace(Name, Vec<JsVal>),
}

/// One call of a projection's `handler` on a run of inputs: what it writes
/// for each input, in order, or its defect.
fn hand_over<'a>(
    def: &ModelDef,
    handler: &Function,
    name: &str,
    run: &RunHandle,
    given: Vec<JsValue>,
    tags: impl ExactSizeIterator<Item = Option<&'a str>>,
) -> Result<Result<Vec<Vec<Written>>, Defect>, Fault> {
    let given: Array = given.into_iter().collect();
    let answer = match handler.call2(&JsValue::UNDEFINED, &given, run.value()) {
        Ok(answer) => answer,
        Err(error) => return Ok(Err(js::describe(&error).into())),
    };
    if answer.is_undefined() || answer.is_null() {
        return Ok(Ok(tags.map(|_| Vec::new()).collect()));
    }
    let answers = js::list(&answer, name).map_err(js::fault)?;
    if answers.len() != tags.len() {
        return Err(js::fault(invalid(format!(
            "{name} answered the writes of {} inputs for a run of {}",
            answers.len(),
            tags.len()
        ))));
    }
    (answers.iter().zip(tags))
        .map(|(answer, tag)| {
            written(def, answer, &format!("{name}({})", tag.unwrap_or("an untagged event")))
        })
        .collect::<Result<_, _>>()
        .map(Ok)
}

/// What a handler answered for one input: a list of writes, or nothing.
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
            Written::Append(stream, snapshot(&js::get(&entry, "event"), || what.to_string())?)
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
pub(crate) fn rewrite_of(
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
        Err(error) => Err(threw(&format!("{}.followsRewrites threw", projection_def.name), &error)),
    }
}

/// A projection's batch in one run: what its `batch` answers for the run,
/// rounded down and at least 1 (upstream's `batchMillis`); 1 without one.
pub(crate) fn batch_of(def: &ModelDef, projection: usize, run: &RunHandle) -> Result<usize, Fault> {
    let projection_def = &def.projections[projection];
    let Some(batch) = &projection_def.batch else {
        return Ok(1);
    };
    let what = format!("{}.batch", projection_def.name);
    let answer = batch
        .call1(&JsValue::UNDEFINED, run.value())
        .map_err(|error| threw(&format!("{what} threw"), &error))?;
    if answer.is_undefined() {
        return Ok(1);
    }
    let size = js::number(&answer, &what).map_err(js::fault)?;
    js::size(size, &what).map_err(js::fault)
}

/// A projection's `rewrite` handler on a run of inputs a rewrite changed, each
/// as `project`'s, with `before` and `after` (`undefined` where there is
/// none) in place of `event`.
pub(crate) fn project_rewrite(
    def: &ModelDef,
    projection: usize,
    rewrite: &Function,
    run: &RunHandle,
    inputs: &[Revised<'_>],
) -> Result<Result<Vec<Vec<Written>>, Defect>, Fault> {
    let projection_def = &def.projections[projection];
    let mut given = Vec::with_capacity(inputs.len());
    for input in inputs {
        given.push(js::object(&[
            ("key", input.key.into()),
            ("route", input.route.map_or(JsValue::UNDEFINED, JsValue::from)),
            ("source", source_of(input.source)),
            ("before", input.before.map_or(JsValue::UNDEFINED, JsVal::to_js)),
            ("after", input.after.map_or(JsValue::UNDEFINED, JsVal::to_js)),
            ("state", input.state.map_or(JsValue::NULL, JsVal::to_js)),
            ("envelope", envelope_of(input.envelope)?),
            ("position", js::int(input.position).map_err(js::fault)?),
        ]));
    }
    let tags = inputs.iter().map(|input| input.after.or(input.before).and_then(JsVal::tag));
    hand_over(def, rewrite, &format!("{}.rewrite", projection_def.name), run, given, tags)
}
