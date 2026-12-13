//! Steps that set what the model runs in.

use super::{text, value};
use crate::Timestamp;
use crate::dynamic::Advance;
use crate::story::DynStory;
use crate::story::Sent;
use crate::time::ClockAt;
use crate::wasm::def::ModelDef;
use crate::wasm::js::{self, get, has};
use crate::wasm::task::{self, NotAResult};
use crate::wasm::value::JsVal;
use js_sys::Function;
use std::fmt;
use wasm_bindgen::JsValue;

/// A `Clock` step: an ISO time or epoch milliseconds.
pub(super) fn clock(story: DynStory, step: &JsValue) -> Result<DynStory, JsValue> {
    let at = get(step, "at");
    Ok(if let Some(text) = at.as_string() {
        story.clock(ClockAt::parse(&text))
    } else {
        let millis = js::nearest(&at, "at")?;
        story.clock(ClockAt::At(Timestamp::from_millis(millis)))
    })
}

/// An `Advance` step: milliseconds, back when negative; anything else is not a duration.
pub(super) fn advance(story: DynStory, step: &JsValue) -> DynStory {
    let by = get(step, "by");
    match js::nearest(&by, "by") {
        Ok(ms) => story.advance(Advance::millis(ms)),
        Err(_) => story.advance(Advance::invalid(js::describe(&by))),
    }
}

/// A `Provide` step: a service's value, or a function that makes it per command.
pub(super) fn provide_step(
    def: &ModelDef,
    story: DynStory,
    step: &JsValue,
) -> Result<DynStory, JsValue> {
    let service = def.service(&text(step, "key")?);
    Ok(if has(step, "make") {
        let make = js::function(&get(step, "make"), "make")?;
        story.provide_with(service, move |sent| provide(&make, sent))
    } else {
        story.provide(service, value(step, "value")?)
    })
}

/// What `provideWith`'s `make` answers for the command a `when` is about to send.
fn provide(make: &Function, sent: &Sent<'_>) -> Result<JsVal, Unmade> {
    let command = sent.value().downcast_ref::<JsVal>().map_or(JsValue::UNDEFINED, JsVal::to_js);
    // Every instance the command names, as upstream's `instancesOf`.
    let refs: js_sys::Array = sent
        .targets
        .iter()
        .map(|stream| {
            js::object(&[
                ("aggregate", stream.origin().name().as_str().into()),
                ("id", stream.key().into()),
            ])
        })
        .collect();
    let answer = make
        .call1(&JsValue::UNDEFINED, &js::object(&[("command", command), ("refs", refs.into())]))
        .map_err(Unmade::Threw)?;
    task::result_of(&answer).map_err(Unmade::NotAResult)?.map_err(Unmade::Failed)
}

/// Why `make` made no service.
enum Unmade {
    Threw(JsValue),
    NotAResult(NotAResult),
    /// It answered `{ok: false, error}`.
    Failed(JsVal),
}

impl fmt::Display for Unmade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unmade::Threw(error) => f.write_str(&js::describe(error)),
            Unmade::NotAResult(not_a_result) => not_a_result.fmt(f),
            // Upstream writes the error as `String(error)`: a string as it is.
            Unmade::Failed(error) => {
                let error = error.to_js();
                f.write_str(&error.as_string().unwrap_or_else(|| js::describe(&error)))
            }
        }
    }
}
