//! The functions of `runtime.js`, and helpers to read and build JavaScript objects.

use crate::Defect;
use crate::dynamic::Fault;
use crate::wasm::driven::Driven;
use js_sys::{Array, BigInt, Function, Number, Object, Promise, Reflect};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/wasm/runtime.js")]
extern "C" {
    #[wasm_bindgen(js_name = recordPanic)]
    pub fn record_panic(message: &str);
    #[wasm_bindgen(js_name = makeError)]
    pub fn make_error(code: &str, message: &str) -> JsValue;
    pub fn describe(error: &JsValue) -> String;
    #[wasm_bindgen(catch)]
    pub fn snapshot(value: &JsValue) -> Result<Array, JsValue>;
    pub fn revive(json: &str) -> JsValue;
    pub fn shown(json: &str) -> String;
    pub fn briefly(json: &str) -> String;
    #[wasm_bindgen(js_name = foldContext)]
    pub fn fold_context(
        key: &str,
        route: &JsValue,
        source: &JsValue,
        state: &JsValue,
        envelope: &JsValue,
        at: &JsValue,
    ) -> JsValue;
    pub fn envelope(
        id: &str,
        stream: &str,
        seq: &JsValue,
        at: &JsValue,
        command_id: &str,
        correlation_id: &str,
    ) -> JsValue;
    #[wasm_bindgen(js_name = partialMatch)]
    pub fn partial_match(expected: &str, actual: &str) -> bool;
    pub fn watch(value: &JsValue, callback: &JsValue);
    pub fn never() -> Promise;
    pub fn idle(callback: &JsValue);
    pub fn drive(driven: Driven) -> Promise;
}

/// A misuse of the API: a value of the wrong shape, a name the model does not have.
pub(crate) fn invalid(message: impl std::fmt::Display) -> JsValue {
    make_error("INVALID", &message.to_string())
}

/// A defect of the model a host ran (upstream's die): nothing decides a
/// command, a handler died, a run died, the model did not settle.
pub(crate) fn defect(defect: impl std::fmt::Display) -> JsValue {
    make_error("DEFECT", &defect.to_string())
}

/// What a wait in a saga run rejects with once the run is interrupted (or
/// once the run it waits for is): the handler stops where it waits, undoes
/// what it did, and ends with `fx.interrupted()`.
pub(crate) fn interrupted(interrupted: impl std::fmt::Display) -> JsValue {
    make_error("INTERRUPTED", &interrupted.to_string())
}

/// A feature of `@alchemy.run/domain` the Rust port does not have.
pub(crate) fn not_ported(feature: impl std::fmt::Display) -> JsValue {
    make_error("NOT_PORTED", &format!("not ported: {feature}"))
}

/// An error of a callback as the runtime holds it: a fault that halts the
/// run, whose payload is the error the run rejects with.
pub(crate) fn fault(error: JsValue) -> Fault {
    Fault::new(describe(&error)).with_payload(error)
}

/// What JavaScript code died with, as the runtime holds it (upstream's defect): it says
/// `String(error)`, and carries `error` itself, not a copy, so a handler reading a dead run's
/// status gets it back as upstream's does.
pub(crate) fn died(error: JsValue) -> Defect {
    Defect::with_value(describe(&error), error)
}

const fn js_value_must_be_send_and_sync_for_defect_and_fault<T: Send + Sync>() {}
const _: () = js_value_must_be_send_and_sync_for_defect_and_fault::<JsValue>();

/// The error a run halted by a fault rejects with: the callback's, or, for a
/// fault the library raised itself, an `INVALID` error with its message.
pub(crate) fn error_of(fault: &Fault) -> JsValue {
    fault.payload::<JsValue>().cloned().unwrap_or_else(|| invalid(fault.message()))
}

/// A callback of the model threw, or answered with something it may not.
pub(crate) fn callback_error(what: &str, error: &JsValue) -> JsValue {
    let made = make_error("CALLBACK", &format!("{what}: {}", describe(error)));
    if let Some(made) = made.dyn_ref::<Object>() {
        let _ = Reflect::set(made, &"cause".into(), error);
    }
    made
}

pub(crate) fn get(value: &JsValue, key: &str) -> JsValue {
    if value.is_object() || value.is_function() {
        Reflect::get(value, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
    } else {
        JsValue::UNDEFINED
    }
}

pub(crate) fn has(value: &JsValue, key: &str) -> bool {
    let found = get(value, key);
    !found.is_undefined()
}

pub(crate) fn object(pairs: &[(&str, JsValue)]) -> JsValue {
    let target = Object::new();
    for (key, value) in pairs {
        let _ = Reflect::set(&target, &JsValue::from_str(key), value);
    }
    target.into()
}

pub(crate) fn string(value: &JsValue, what: &str) -> Result<String, JsValue> {
    value
        .as_string()
        .ok_or_else(|| invalid(format!("{what} must be a string, not {}", describe(value))))
}

pub(crate) fn strings(value: &JsValue, what: &str) -> Result<Vec<String>, JsValue> {
    if value.is_undefined() {
        return Ok(Vec::new());
    }
    array(value, what)?.iter().map(|item| string(&item, what)).collect()
}

pub(crate) fn array(value: &JsValue, what: &str) -> Result<Array, JsValue> {
    if Array::is_array(value) {
        Ok(value.clone().unchecked_into())
    } else {
        Err(invalid(format!("{what} must be an array, not {}", describe(value))))
    }
}

pub(crate) fn list(value: &JsValue, what: &str) -> Result<Vec<JsValue>, JsValue> {
    if value.is_undefined() {
        return Ok(Vec::new());
    }
    Ok(array(value, what)?.iter().collect())
}

pub(crate) fn function(value: &JsValue, what: &str) -> Result<Function, JsValue> {
    value
        .dyn_ref::<Function>()
        .cloned()
        .ok_or_else(|| invalid(format!("{what} must be a function, not {}", describe(value))))
}

pub(crate) fn optional_function(value: &JsValue, what: &str) -> Result<Option<Function>, JsValue> {
    if value.is_undefined() { Ok(None) } else { function(value, what).map(Some) }
}

pub(crate) fn optional_string(value: &JsValue, what: &str) -> Result<Option<String>, JsValue> {
    if value.is_undefined() { Ok(None) } else { string(value, what).map(Some) }
}

/// A list of strings, or `None` when it is not given (`strings` reads that as `[]`).
pub(crate) fn optional_strings(
    value: &JsValue,
    what: &str,
) -> Result<Option<Vec<String>>, JsValue> {
    if value.is_undefined() { Ok(None) } else { strings(value, what).map(Some) }
}

/// A boolean option: `false` when it is not given.
pub(crate) fn flag(value: &JsValue, what: &str) -> Result<bool, JsValue> {
    if value.is_undefined() {
        return Ok(false);
    }
    value
        .as_bool()
        .ok_or_else(|| invalid(format!("{what} must be a boolean, not {}", describe(value))))
}

pub(crate) fn number(value: &JsValue, what: &str) -> Result<f64, JsValue> {
    value
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or_else(|| invalid(format!("{what} must be a finite number, not {}", describe(value))))
}

/// A number of milliseconds that is a duration: finite and not negative.
pub(crate) fn millis(value: &JsValue, what: &str) -> Result<u64, JsValue> {
    let ms = number(value, what)?;
    if ms < 0.0 {
        return Err(invalid(format!("{what} must not be negative, not {ms}")));
    }
    whole(ms.round(), what)
}

/// A count: a whole number, not negative.
pub(crate) fn count(value: &JsValue, what: &str) -> Result<u64, JsValue> {
    let n = number(value, what)?;
    if n < 0.0 || n.fract() != 0.0 {
        return Err(invalid(format!("{what} must be a whole number, not {n}")));
    }
    whole(n, what)
}

/// A finite JS number as the nearest integer.
///
/// # Errors
/// `INVALID`: not a finite number, or one past i64's bounds.
pub(crate) fn nearest(value: &JsValue, what: &str) -> Result<i64, JsValue> {
    whole(number(value, what)?.round(), what)
}

/// A page size as upstream reads one: rounded down and at least 1 (the
/// query then holds it to its own largest).
///
/// # Errors
/// `INVALID`: `NaN`.
pub(crate) fn page_size(n: f64, what: &str) -> Result<u32, JsValue> {
    whole(n.floor().clamp(1.0, f64::from(u32::MAX)), what)
}

/// A JS number that is a safe integer (within ±(2^53 − 1), where every
/// integer is exact) as a `T`.
///
/// # Errors
/// `INVALID`: a fraction, an infinity, NaN, a number past those bounds, or
/// one `T` does not hold.
pub(crate) fn whole<T: TryFrom<i64>>(n: f64, what: &str) -> Result<T, JsValue> {
    let number = JsValue::from_f64(n);
    Number::is_safe_integer(&number)
        .then(|| BigInt::new(&number).ok())
        .flatten()
        .and_then(|int| i64::try_from(int).ok())
        .and_then(|int| T::try_from(int).ok())
        .ok_or_else(|| invalid(format!("{what} is out of range: {n}")))
}

/// An integer as a JS number, exactly.
///
/// # Errors
/// `INVALID`: past ±(2^53 − 1), where a JS number no longer holds every integer.
pub(crate) fn int<T: Copy + std::fmt::Display>(n: T) -> Result<JsValue, JsValue>
where
    Number: TryFrom<T>,
{
    Number::try_from(n).map(JsValue::from).map_err(|_| {
        invalid(format!(
            "{n} is out of range: a JS number holds every integer only up to ±{}",
            Number::MAX_SAFE_INTEGER
        ))
    })
}

/// A key or an id: a string, or a number written as one.
pub(crate) fn key(value: &JsValue, what: &str) -> Result<String, JsValue> {
    if let Some(text) = value.as_string() {
        return Ok(text);
    }
    if let Some(n) = value.as_f64() {
        return Ok(describe(&JsValue::from_f64(n)));
    }
    Err(invalid(format!("{what} must be a string, not {}", describe(value))))
}
