//! Steps that set what the model runs in: `Clock`, `Advance` and `Provide`.

use super::{text, value};
use crate::def::ModelDef;
use crate::js::{self, get, has};
use crate::task;
use crate::value::{JsCommand, JsVal};
use alchemy_domain_test::dynamic::{Advance, ClockAt, DynScenario};
use alchemy_domain_test::story::Sent;
use alchemy_domain_test::time::Timestamp;
use js_sys::Function;
use wasm_bindgen::JsValue;

/// A `Clock` step: an ISO time or epoch milliseconds.
pub(super) fn clock(sc: DynScenario, step: &JsValue) -> Result<DynScenario, JsValue> {
    let at = get(step, "at");
    Ok(if let Some(text) = at.as_string() {
        sc.clock(ClockAt::parse(&text))
    } else {
        let millis = js::nearest(js::number(&at, "at")?);
        sc.clock(ClockAt::At(Timestamp::from_millis(millis)))
    })
}

/// An `Advance` step: milliseconds, back when negative; anything else is not a duration.
pub(super) fn advance(sc: DynScenario, step: &JsValue) -> DynScenario {
    let by = get(step, "by");
    match by.as_f64().filter(|ms| ms.is_finite()) {
        Some(ms) => sc.advance(Advance::millis(js::nearest(ms))),
        None => sc.advance(Advance::Invalid(js::describe(&by))),
    }
}

/// A `Provide` step: a service's value, or a function that makes it per command.
pub(super) fn provide_step(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let service = def.service(&text(step, "key")?);
    Ok(if has(step, "make") {
        let make = js::function(&get(step, "make"), "make")?;
        sc.provide_with(service, move |sent| provide(&make, sent))
    } else {
        sc.provide(service, value(step, "value")?)
    })
}

/// What `provideWith`'s `make` answers for the command a `when` is about to send.
fn provide(make: &Function, sent: &Sent<'_>) -> Result<JsVal, String> {
    let command = sent
        .value()
        .downcast_ref::<JsCommand>()
        .map_or(JsValue::UNDEFINED, |command| command.payload.to_js());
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
        .call1(
            &JsValue::UNDEFINED,
            &js::object(&[("command", command), ("refs", refs.into())]),
        )
        .map_err(|error| js::describe(&error))?;
    match task::result_of(&answer)? {
        Ok(service) => Ok(service),
        // Upstream writes the error as `String(error)`: a string as it is.
        Err(error) => Err(error
            .to_js()
            .as_string()
            .unwrap_or_else(|| js::describe(&error.to_js()))),
    }
}
