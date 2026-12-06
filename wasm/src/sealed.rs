//! Sealed values at the binding's edge. Upstream keeps a sealed value as
//! `{subject, box}` (Vault.ts): its box is `plain.<json>` until a command
//! carries it in, and `clear.<json>` once the story's vault (`VaultTest`)
//! has sealed it. The library's [`Sealed`] holds which it is, and its
//! [`Seal`] and its vault seal and open it; this reads and writes the box.

use crate::js;
use crate::value::JsVal;
use alchemy_domain_test::message::Message;
use alchemy_domain_test::vault::{Seal, Sealed};
use js_sys::{Array, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};

const PLAIN: &str = "plain.";
const CLEAR: &str = "clear.";

/// Upstream's `isSealedJson`: an object with exactly a string `subject`
/// and a string `box`.
fn as_sealed(value: &JsValue) -> Option<(String, String)> {
    let object = value.dyn_ref::<Object>()?;
    if Array::is_array(value) || Object::keys(object).length() != 2 {
        return None;
    }
    Some((
        js::get(value, "subject").as_string()?,
        js::get(value, "box").as_string()?,
    ))
}

/// The subject of the first sealed value in a value's JSON that is still
/// plain, if any (upstream's `findPlain`). JSON that holds no `"plain.`
/// holds no plain box, and is not walked.
pub fn find_plain(json: &str) -> Option<String> {
    if !json.contains("\"plain.") {
        return None;
    }
    plain_in(&js::revive(json))
}

fn plain_in(value: &JsValue) -> Option<String> {
    if let Some((subject, boxed)) = as_sealed(value) {
        return boxed.starts_with(PLAIN).then_some(subject);
    }
    let object = value.dyn_ref::<Object>()?;
    Object::values(object)
        .iter()
        .find_map(|inner| plain_in(&inner))
}

/// A value with each value in it still waiting to be sealed sealed, as
/// `seal` seals it (upstream's `settle`): the value itself when none is.
pub fn seal_all(value: &JsVal, seal: &mut Seal) -> JsVal {
    let revived = value.to_js();
    if !seal_in(&revived, seal) {
        return value.clone();
    }
    // `revived` is `JSON.parse`'s output with a box's string replaced: no
    // function, symbol, BigInt or cycle, so `JSON.stringify` (the snapshot)
    // takes it back. Only a global `toJSON` someone set on `Object.prototype`
    // could make it throw, and that breaks every snapshot the binding takes.
    JsVal::from_js(&revived).expect("JSON data with a string replaced is JSON data")
}

/// Seal what waits to be sealed in a value, in place: whether anything was.
fn seal_in(value: &JsValue, seal: &mut Seal) -> bool {
    if let Some((subject, boxed)) = as_sealed(value) {
        let Some(plain) = boxed.strip_prefix(PLAIN) else {
            return false;
        };
        let mut sealed = Sealed::plain(subject, plain.to_string());
        sealed.seal(seal);
        let _ = Reflect::set(value, &"box".into(), &box_of(&sealed, plain).into());
        return true;
    }
    let Some(object) = value.dyn_ref::<Object>() else {
        return false;
    };
    let mut changed = false;
    for key in Object::keys(object) {
        let inner = Reflect::get(value, &key).unwrap_or(JsValue::UNDEFINED);
        changed |= seal_in(&inner, seal);
    }
    changed
}

/// The box of a sealed value that holds `json`.
fn box_of(sealed: &Sealed<String>, json: &str) -> String {
    let held = if sealed.is_plain() { PLAIN } else { CLEAR };
    format!("{held}{json}")
}

/// A sealed value as upstream keeps it: `{subject, box}`.
pub fn write(sealed: &Sealed<String>, json: &str) -> JsValue {
    js::object(&[
        ("subject", sealed.subject().into()),
        ("box", box_of(sealed, json).into()),
    ])
}

/// Why a value does not open.
pub enum Unopened {
    /// It is not a sealed value: a misuse.
    NotSealed,
    /// Its box is neither plain nor one the story's vault sealed (upstream's
    /// `VaultError`, a failure the caller handles).
    Foreign { subject: String },
}

/// A sealed value as upstream keeps it, read into the library's.
pub fn read(value: &JsValue) -> Result<Sealed<String>, Unopened> {
    let (subject, boxed) = as_sealed(value).ok_or(Unopened::NotSealed)?;
    if let Some(plain) = boxed.strip_prefix(PLAIN) {
        Ok(Sealed::plain(subject, plain.to_string()))
    } else if let Some(clear) = boxed.strip_prefix(CLEAR) {
        Ok(Sealed::in_test(subject, clear.to_string()))
    } else {
        Err(Unopened::Foreign { subject })
    }
}

/// Open a sealed value as upstream keeps it with the story's vault, as
/// JavaScript gets it: `{ok: true, value: {value} | null}` (`null` once its
/// subject's key is shredded), or `{ok: false, error: {_tag: "VaultError",
/// subject, reason}}` for a box the story's vault did not seal.
///
/// # Errors
/// A value that is not a sealed one.
pub fn open(
    open: impl FnOnce(&Sealed<String>) -> Option<String>,
    value: &JsValue,
) -> Result<JsValue, JsValue> {
    match read(value) {
        Ok(sealed) => {
            let inside = open(&sealed).map_or(JsValue::NULL, |json| {
                js::object(&[("value", js::revive(&json))])
            });
            Ok(js::object(&[("ok", true.into()), ("value", inside)]))
        }
        Err(Unopened::Foreign { subject }) => Ok(js::object(&[
            ("ok", false.into()),
            (
                "error",
                js::object(&[
                    ("_tag", "VaultError".into()),
                    ("subject", subject.into()),
                    ("reason", "the box was not sealed by the test vault".into()),
                ]),
            ),
        ])),
        Err(Unopened::NotSealed) => Err(js::invalid("only a sealed value ({subject, box}) opens")),
    }
}
