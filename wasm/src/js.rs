//! The functions of `js/runtime.js`, and helpers to read and build JavaScript objects.

use crate::driven::Driven;
use alchemy_domain_test::dynamic::Fault;
use js_sys::{Array, Function, Object, Promise, Reflect};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/js/runtime.js")]
extern "C" {
    #[wasm_bindgen(js_name = recordPanic)]
    pub fn record_panic(message: &str);
    #[wasm_bindgen(js_name = makeError)]
    pub fn make_error(code: &str, message: &str) -> JsValue;
    pub fn describe(error: &JsValue) -> String;
    #[wasm_bindgen(catch)]
    pub fn snapshot(value: &JsValue) -> Result<Array, JsValue>;
    pub fn revive(json: &str) -> JsValue;
    #[wasm_bindgen(js_name = partialMatch)]
    pub fn partial_match(expected: &str, actual: &str) -> bool;
    pub fn watch(value: &JsValue, callback: &JsValue);
    pub fn never() -> Promise;
    pub fn idle(callback: &JsValue);
    pub fn drive(driven: Driven) -> Promise;
}

/// A misuse of the API: a value of the wrong shape, a name the model does not have.
pub fn invalid(message: impl std::fmt::Display) -> JsValue {
    make_error("INVALID", &message.to_string())
}

/// A defect of the model a host ran (upstream's die): nothing decides a
/// command, a handler died, a run died, the model did not settle.
pub fn defect(defect: impl std::fmt::Display) -> JsValue {
    make_error("DEFECT", &defect.to_string())
}

/// What a wait in a saga run rejects with once the run is interrupted (or
/// once the run it waits for is): the handler stops where it waits, undoes
/// what it did, and ends with `fx.interrupted()`.
pub fn interrupted(interrupted: impl std::fmt::Display) -> JsValue {
    make_error("INTERRUPTED", &interrupted.to_string())
}

/// A feature of `@alchemy.run/domain` the Rust port does not have.
pub fn not_ported(feature: impl std::fmt::Display) -> JsValue {
    make_error("NOT_PORTED", &format!("not ported: {feature}"))
}

/// An error of a callback as the runtime holds it: a fault that halts the
/// run, whose payload is the error the run rejects with.
pub fn fault(error: JsValue) -> Fault {
    Fault::new(describe(&error)).with_payload(Rc::new(error))
}

/// The error a run halted by a fault rejects with: the callback's, or, for a
/// fault the library raised itself, an `INVALID` error with its message.
pub fn error_of(fault: &Fault) -> JsValue {
    fault
        .payload()
        .and_then(|payload| payload.downcast_ref::<JsValue>())
        .cloned()
        .unwrap_or_else(|| invalid(fault.message()))
}

/// A callback of the model threw, or answered with something it may not.
pub fn callback_error(what: &str, error: &JsValue) -> JsValue {
    let made = make_error("CALLBACK", &format!("{what}: {}", describe(error)));
    if let Some(made) = made.dyn_ref::<Object>() {
        let _ = Reflect::set(made, &"cause".into(), error);
    }
    made
}

pub fn get(value: &JsValue, key: &str) -> JsValue {
    if value.is_object() || value.is_function() {
        Reflect::get(value, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
    } else {
        JsValue::UNDEFINED
    }
}

pub fn has(value: &JsValue, key: &str) -> bool {
    let found = get(value, key);
    !found.is_undefined()
}

pub fn object(pairs: &[(&str, JsValue)]) -> JsValue {
    let target = Object::new();
    for (key, value) in pairs {
        let _ = Reflect::set(&target, &JsValue::from_str(key), value);
    }
    target.into()
}

pub fn string(value: &JsValue, what: &str) -> Result<String, JsValue> {
    value
        .as_string()
        .ok_or_else(|| invalid(format!("{what} must be a string, not {}", describe(value))))
}

pub fn strings(value: &JsValue, what: &str) -> Result<Vec<String>, JsValue> {
    if value.is_undefined() {
        return Ok(Vec::new());
    }
    array(value, what)?
        .iter()
        .map(|item| string(&item, what))
        .collect()
}

pub fn array(value: &JsValue, what: &str) -> Result<Array, JsValue> {
    if Array::is_array(value) {
        Ok(value.clone().unchecked_into())
    } else {
        Err(invalid(format!(
            "{what} must be an array, not {}",
            describe(value)
        )))
    }
}

pub fn list(value: &JsValue, what: &str) -> Result<Vec<JsValue>, JsValue> {
    if value.is_undefined() {
        return Ok(Vec::new());
    }
    Ok(array(value, what)?.iter().collect())
}

pub fn function(value: &JsValue, what: &str) -> Result<Function, JsValue> {
    value.dyn_ref::<Function>().cloned().ok_or_else(|| {
        invalid(format!(
            "{what} must be a function, not {}",
            describe(value)
        ))
    })
}

pub fn optional_function(value: &JsValue, what: &str) -> Result<Option<Function>, JsValue> {
    if value.is_undefined() {
        Ok(None)
    } else {
        function(value, what).map(Some)
    }
}

/// A boolean option: `false` when it is not given.
pub fn flag(value: &JsValue, what: &str) -> Result<bool, JsValue> {
    if value.is_undefined() {
        return Ok(false);
    }
    value
        .as_bool()
        .ok_or_else(|| invalid(format!("{what} must be a boolean, not {}", describe(value))))
}

pub fn number(value: &JsValue, what: &str) -> Result<f64, JsValue> {
    value.as_f64().filter(|n| n.is_finite()).ok_or_else(|| {
        invalid(format!(
            "{what} must be a finite number, not {}",
            describe(value)
        ))
    })
}

/// A number of milliseconds that is a duration: finite and not negative.
pub fn millis(value: &JsValue, what: &str) -> Result<u64, JsValue> {
    let ms = number(value, what)?;
    if ms < 0.0 {
        return Err(invalid(format!("{what} must not be negative, not {ms}")));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rounded and not negative: `as` saturates past u64's largest"
    )]
    Ok(ms.round() as u64)
}

/// A count: a whole number, not negative.
pub fn count(value: &JsValue, what: &str) -> Result<u64, JsValue> {
    let n = number(value, what)?;
    if n < 0.0 || n.fract() != 0.0 {
        return Err(invalid(format!("{what} must be a whole number, not {n}")));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole and not negative: `as` saturates past u64's largest"
    )]
    Ok(n as u64)
}

/// A JS number as the nearest integer: `as` saturates past i64's bounds.
#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded first: `as` saturates what lies past i64's bounds"
)]
pub fn nearest(n: f64) -> i64 {
    n.round() as i64
}

/// An integer as a JS number, a double: past 2^53 it rounds, as it does in JavaScript.
#[expect(
    clippy::cast_precision_loss,
    reason = "a JS number is a double: integers past 2^53 round, as in JavaScript"
)]
pub fn int(n: i64) -> JsValue {
    JsValue::from_f64(n as f64)
}

/// An unsigned integer as a JS number, a double: past 2^53 it rounds, as it does in JavaScript.
#[expect(
    clippy::cast_precision_loss,
    reason = "a JS number is a double: integers past 2^53 round, as in JavaScript"
)]
pub fn uint(n: u64) -> JsValue {
    JsValue::from_f64(n as f64)
}

/// A key or an id: a string, or a number written as one.
pub fn key(value: &JsValue, what: &str) -> Result<String, JsValue> {
    if let Some(text) = value.as_string() {
        return Ok(text);
    }
    if let Some(n) = value.as_f64() {
        return Ok(describe(&JsValue::from_f64(n)));
    }
    Err(invalid(format!(
        "{what} must be a string, not {}",
        describe(value)
    )))
}
