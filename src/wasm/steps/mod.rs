//! A story's steps, read from JavaScript into the library's `DynStory`.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;

use calls::{answer, call, returned};
use commands::{given, then, when};
use environment::{advance, clock, provide_step};
use reads::{emitted, query, streamed, view};
use revisions::{compact, rewrite};
use sagas::{saga, signal, start};

use crate::block::StreamRef;
use crate::driver::InMemory;
use crate::dynamic::Val;
use crate::story::DynStory;
use crate::story::step::Check;
use crate::wasm::adapters;
use crate::wasm::def::{Defined, ModelDef};
use crate::wasm::dialect::Upstream;
use crate::wasm::js::{self, get, has, invalid, not_ported};
use crate::wasm::value::JsVal;
use js_sys::{Function, Reflect};
use wasm_bindgen::JsValue;

/// The steps of upstream's `Story` the port does not have.
const UNPORTED_STEPS: [(&str, &str); 2] = [("Probe", "Story.probe"), ("Loose", "Story.loose")];

/// The model in memory a story runs on: which systems it stubs, and the
/// adapters of the others.
pub(crate) fn configure(defined: &Defined, options: &JsValue) -> Result<InMemory, JsValue> {
    let def = &defined.def;
    if has(options, "host") {
        return Err(not_ported("Story.make's host (processes hosted beside the model)"));
    }
    let mut model = InMemory::new(defined.model.clone());
    let mut stubbed = vec![false; def.operations.len()];
    for system in js::strings(&get(options, "stub"), "options.stub")? {
        for at in def.operations_of(&system)? {
            stubbed[at] = true;
            model = model.stub_operation(&def.operations[at].reference());
        }
    }
    for adapting in adapters::read(def, options, &stubbed)? {
        model = model.adapt_operation(&adapting.operation, adapting.adapter());
    }
    Ok(model)
}

/// The steps, as a story told in upstream's dialect.
pub(crate) fn build(def: &ModelDef, steps: &JsValue) -> Result<DynStory, JsValue> {
    let steps = js::array(steps, "the steps")?;
    let mut story = DynStory::new().dialect(Upstream);
    for (index, step) in steps.iter().enumerate() {
        let tag = get(&step, "_tag").as_string().unwrap_or_default();
        story = apply(def, story, &step, &tag).inspect_err(|error| {
            if let Some(message) = get(error, "message").as_string() {
                let _ = Reflect::set(
                    error,
                    &"message".into(),
                    &format!("step {} ({tag}): {message}", index + 1).into(),
                );
            }
        })?;
    }
    Ok(story)
}

fn value(step: &JsValue, key: &str) -> Result<JsVal, JsValue> {
    JsVal::from_js(&get(step, key))
}

fn text(step: &JsValue, key: &str) -> Result<String, JsValue> {
    js::string(&get(step, key), key)
}

/// A JavaScript predicate as a check: it passes when it answers truthy, and
/// fails when it answers falsy or throws.
fn predicate(check: Function) -> impl Fn(&Val) -> bool + 'static {
    move |value: &Val| {
        value.downcast_ref::<JsVal>().is_some_and(|value| {
            check.call1(&JsValue::UNDEFINED, &value.to_js()).is_ok_and(|answer| answer.is_truthy())
        })
    }
}

/// Upstream's partial match as a check: the fields of an expected object
/// match, recursively; anything else compares as JSON. The report shows the
/// pattern as it was given.
fn partial(expected: JsVal) -> Check {
    let pattern = expected.clone();
    Check::matching(Val::new(expected), move |actual: &Val| {
        actual
            .downcast_ref::<JsVal>()
            .is_some_and(|actual| js::partial_match(pattern.json(), actual.json()))
    })
}

/// The check a step gives: `expected` (equal), `partial`, or `check` (a predicate).
fn check(step: &JsValue) -> Result<Check, JsValue> {
    let given: Vec<&str> =
        ["expected", "partial", "check"].into_iter().filter(|key| has(step, key)).collect();
    match given.as_slice() {
        ["expected"] => value(step, "expected").map(|expected| Check::equals(Val::new(expected))),
        ["partial"] => value(step, "partial").map(partial),
        ["check"] => {
            js::function(&get(step, "check"), "check").map(|check| Check::holds(predicate(check)))
        }
        _ => Err(invalid("give one of expected, partial or check")),
    }
}

/// An aggregate instance a step names: `aggregate` and `id`.
fn instance(def: &ModelDef, step: &JsValue) -> Result<StreamRef, JsValue> {
    def.instance(&text(step, "aggregate")?, js::key(&get(step, "id"), "id")?)
}

fn apply(def: &ModelDef, story: DynStory, step: &JsValue, tag: &str) -> Result<DynStory, JsValue> {
    if let Some((_, feature)) = UNPORTED_STEPS.iter().find(|(kind, _)| *kind == tag) {
        return Err(not_ported(feature));
    }
    Ok(match tag {
        "Given" => given(def, story, step)?,
        "When" => when(story, step)?,
        "Then" => then(def, story, step)?,
        "Rewrite" => rewrite(def, story, step)?,
        "Compact" => compact(def, story, step)?,
        "Shred" => story.shred(text(step, "subject")?),
        "Rejected" => story.rejected(Val::new(value(step, "rejection")?)),
        "Replied" => story.replied(Val::new(value(step, "reply")?)),
        "State" => story.state(&instance(def, step)?, check(step)?),
        "View" => view(def, story, step)?,
        "Emitted" => emitted(def, story, step)?,
        "Streamed" => streamed(def, story, step)?,
        "Query" => query(def, story, step)?,
        "Call" => call(def, story, step)?,
        "Answer" => answer(def, story, step)?,
        "Returned" => returned(def, story, step)?,
        "Clock" => clock(story, step)?,
        "Advance" => advance(story, step),
        "Provide" => provide_step(def, story, step)?,
        "Start" => start(def, story, step)?,
        "Signal" => signal(def, story, step)?,
        "Saga" => saga(def, story, step)?,
        "" => return Err(invalid("a step is an object with a _tag")),
        other => return Err(invalid(format!("there is no step {other}"))),
    })
}
