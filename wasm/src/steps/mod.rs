//! A story's steps, read from JavaScript into the library's `DynScenario`.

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

use crate::adapters;
use crate::def::{Defined, ModelDef};
use crate::dialect::Upstream;
use crate::js::{self, get, has, invalid, not_ported};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::{Check, DynScenario, DynStory, StreamRef, Val};
use alchemy_domain_test::story::Story;
use js_sys::{Function, Reflect};
use wasm_bindgen::JsValue;

/// The steps of upstream's `Story` the port does not have.
const UNPORTED_STEPS: [(&str, &str); 2] = [("Probe", "Story.probe"), ("Loose", "Story.loose")];

/// Configure the runner: which systems the story stubs, and the adapters of the others.
pub fn configure(defined: &Defined, options: &JsValue) -> Result<Story, JsValue> {
    let def = &defined.def;
    if has(options, "host") {
        return Err(not_ported(
            "Story.make's host (processes hosted beside the model)",
        ));
    }
    let mut story = Story::new(defined.model.clone()).dialect(Upstream);
    let mut stubbed = vec![false; def.operations.len()];
    for system in js::strings(&get(options, "stub"), "options.stub")? {
        for at in def.operations_of(&system)? {
            stubbed[at] = true;
            story = story.stub_operation(&def.operations[at].reference());
        }
    }
    for adapting in adapters::read(def, options, &stubbed)? {
        let call = adapting.call();
        story = if adapting.observes_calls {
            story.adapt_operation_observing(&adapting.operation, call)
        } else {
            story.adapt_operation(&adapting.operation, move |args: Val| call(args, None))
        };
    }
    Ok(story)
}

/// The steps, as a scenario.
pub fn build(def: &ModelDef, steps: &JsValue) -> Result<DynScenario, JsValue> {
    let steps = js::array(steps, "the steps")?;
    let mut scenario = DynScenario::new();
    for (index, step) in steps.iter().enumerate() {
        let tag = get(&step, "_tag").as_string().unwrap_or_default();
        scenario = apply(def, scenario, &step, &tag).inspect_err(|error| {
            if let Some(message) = get(error, "message").as_string() {
                let _ = Reflect::set(
                    error,
                    &"message".into(),
                    &format!("step {} ({tag}): {message}", index + 1).into(),
                );
            }
        })?;
    }
    Ok(scenario)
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
            check
                .call1(&JsValue::UNDEFINED, &value.to_js())
                .is_ok_and(|answer| answer.is_truthy())
        })
    }
}

/// Upstream's partial match as a check: the fields of an expected object
/// match, recursively; anything else compares as JSON. The report shows the
/// pattern as it was given.
fn partial(expected: JsVal) -> Check {
    let pattern = expected.clone();
    Check::matching(expected, move |actual: &Val| {
        actual
            .downcast_ref::<JsVal>()
            .is_some_and(|actual| js::partial_match(pattern.json(), actual.json()))
    })
}

/// The check a step gives: `expected` (equal), `partial`, or `check` (a predicate).
fn check(step: &JsValue) -> Result<Check, JsValue> {
    let given: Vec<&str> = ["expected", "partial", "check"]
        .into_iter()
        .filter(|key| has(step, key))
        .collect();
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
fn instance(def: &ModelDef, step: &JsValue) -> Result<(usize, StreamRef), JsValue> {
    let at = def.aggregate(&text(step, "aggregate")?)?;
    let id = js::key(&get(step, "id"), "id")?;
    Ok((
        at,
        StreamRef::aggregate(def.aggregates[at].name.clone(), id),
    ))
}

fn apply(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
    tag: &str,
) -> Result<DynScenario, JsValue> {
    if let Some((_, feature)) = UNPORTED_STEPS.iter().find(|(kind, _)| *kind == tag) {
        return Err(not_ported(feature));
    }
    Ok(match tag {
        "Given" => given(def, sc, step)?,
        "When" => when(def, sc, step)?,
        "Then" => then(def, sc, step)?,
        "Rewrite" => rewrite(def, sc, step)?,
        "Compact" => compact(def, sc, step)?,
        "Shred" => sc.shred(text(step, "subject")?),
        "Rejected" => sc.rejected(Val::new(value(step, "rejection")?)),
        "Replied" => sc.replied(Val::new(value(step, "reply")?)),
        "State" => {
            let (_, stream) = instance(def, step)?;
            sc.state(&stream, check(step)?)
        }
        "View" => view(def, sc, step)?,
        "Emitted" => emitted(def, sc, step)?,
        "Streamed" => streamed(def, sc, step)?,
        "Query" => query(def, sc, step)?,
        "Call" => call(def, sc, step)?,
        "Answer" => answer(def, sc, step)?,
        "Returned" => returned(def, sc, step)?,
        "Clock" => clock(sc, step)?,
        "Advance" => advance(sc, step),
        "Provide" => provide_step(def, sc, step)?,
        "Start" => start(def, sc, step)?,
        "Signal" => signal(def, sc, step)?,
        "Saga" => saga(def, sc, step)?,
        "" => return Err(invalid("a step is an object with a _tag")),
        other => return Err(invalid(format!("there is no step {other}"))),
    })
}

fn optional_text(step: &JsValue, key: &str) -> Result<Option<String>, JsValue> {
    let found = get(step, key);
    if found.is_undefined() {
        Ok(None)
    } else {
        js::string(&found, key).map(Some)
    }
}
