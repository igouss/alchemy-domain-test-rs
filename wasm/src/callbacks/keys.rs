//! Upstream's `keyRoute`: the keys (and routes) a `keyOf` sends an event to.

use super::source_of;
use crate::def::{Handlers, ModelDef, SourceDef};
use crate::js::{self, callback_error};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::{Fault, Name};
use alchemy_domain_test::view::To;
use js_sys::{Array, Function, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};

/// What a keyOf function answered: a key, `{key, route}`, or a list of them.
fn targets(answer: &JsValue, route: Option<&Name>, what: &str) -> Result<Vec<To>, JsValue> {
    if answer.is_undefined() || answer.is_null() {
        return Ok(Vec::new());
    }
    if Array::is_array(answer) {
        let mut found = Vec::new();
        for item in Array::from(answer).iter() {
            found.extend(targets(&item, route, what)?);
        }
        return Ok(found);
    }
    if answer.is_object() && js::has(answer, "key") {
        let route = js::get(answer, "route")
            .as_string()
            .map(Name::from)
            .or_else(|| route.cloned());
        let key = js::key(&js::get(answer, "key"), what)?;
        return Ok(vec![To { key, route }]);
    }
    Ok(vec![To {
        key: js::key(answer, what)?,
        route: route.cloned(),
    }])
}

/// One event a `keyOf` keys: where it came from, the source's state after
/// it (a view's, none for an aggregate), and its envelope.
pub struct Keyed<'a> {
    pub source: SourceDef,
    pub id: &'a str,
    pub event: &'a JsVal,
    pub state: Option<&'a JsVal>,
    /// As `delivered_envelope` makes it.
    pub envelope: JsValue,
}

/// The arguments of a `keyOf`: `(event, source, state, envelope)`.
fn key_args(def: &ModelDef, keyed: &Keyed<'_>) -> Array {
    [
        keyed.event.to_js(),
        source_of(def, keyed.source, keyed.id),
        keyed.state.map_or(JsValue::NULL, JsVal::to_js),
        keyed.envelope.clone(),
    ]
    .iter()
    .collect()
}

/// upstream's `keyRoute` (Kernel.ts): `keyOf` by event tag, then by source
/// name; a function names keys, an object of routes one per route; without
/// an entry, the key is the source's id.
pub(super) fn routed_keys(
    def: &ModelDef,
    block: &str,
    key_of: Option<&Handlers>,
    keyed: &Keyed<'_>,
) -> Result<Vec<To>, Fault> {
    let name = def.source_name(keyed.source);
    let tag = keyed.event.tag();
    let what = format!("{block}.keyOf({})", tag.unwrap_or("an untagged event"));
    let entry = key_of.map_or(JsValue::UNDEFINED, |h| h.routes(tag, name));
    let call = |function: &Function, route: Option<&Name>| {
        Reflect::apply(function, &JsValue::UNDEFINED, &key_args(def, keyed))
            .map_err(|error| callback_error(&format!("{what} threw"), &error))
            .and_then(|answer| targets(&answer, route, &what))
    };
    let found = if entry.is_undefined() || entry.is_null() {
        // The identity route: the key is the source's id.
        Ok(vec![To::key(keyed.id)])
    } else if let Some(function) = entry.dyn_ref::<Function>() {
        call(function, None)
    } else {
        // Named routes, each to the key its function names.
        let routes: Object = entry.clone().unchecked_into();
        let mut found = Vec::new();
        for route in Object::keys(&routes).iter() {
            let route = Name::from(route.as_string().unwrap_or_default());
            let Ok(function) = js::get(&entry, &route).dyn_into::<Function>() else {
                continue;
            };
            found.extend(call(&function, Some(&route)).map_err(js::fault)?);
        }
        Ok(found)
    };
    found.map_err(js::fault)
}
