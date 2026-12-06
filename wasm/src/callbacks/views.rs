//! A view's callbacks: its keys, `evolve` and `emit`.

use super::keys::{Keyed, routed_keys};
use super::{snapshot, source_of, threw};
use crate::def::{ModelDef, SourceDef};
use crate::js;
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Fault;
use alchemy_domain_test::view::To;
use js_sys::{Array, Reflect};
use wasm_bindgen::JsValue;

/// One event as a view folds it into one key: where it came from, and the key and route.
pub struct Folding<'a> {
    pub source: SourceDef,
    pub id: &'a str,
    pub key: &'a str,
    pub route: Option<&'a str>,
    pub event: &'a JsVal,
    /// The source's state after the event: a view's, or none for an aggregate.
    pub state: Option<&'a JsVal>,
    pub at: i64,
    /// As `delivered_envelope` makes it.
    pub envelope: JsValue,
}

/// What a view's handlers get beside the state and the event, upstream's fold context.
fn context(def: &ModelDef, folding: &Folding<'_>) -> Result<JsValue, Fault> {
    Ok(js::fold_context(
        folding.key,
        &folding.route.map_or(JsValue::UNDEFINED, JsValue::from),
        &source_of(def, folding.source, folding.id),
        &folding.state.map_or(JsValue::NULL, JsVal::to_js),
        &folding.envelope,
        &js::int(folding.at).map_err(js::fault)?,
    ))
}

/// The keys a view's `keyOf` sends an event to; `state` is a view source's state after it.
pub fn view_keys(def: &ModelDef, view: usize, keyed: &Keyed<'_>) -> Result<Vec<To>, Fault> {
    let view_def = &def.views[view];
    routed_keys(def, &view_def.name, view_def.key_of.as_ref(), keyed)
}

/// A view's `evolve` for one event: the key's state after it.
pub fn view_fold(
    def: &ModelDef,
    view: usize,
    folding: &Folding<'_>,
    state: &JsVal,
) -> Result<JsVal, Fault> {
    let name = def.source_name(folding.source);
    let def_view = &def.views[view];
    let tag = folding.event.tag();
    if def_view.initial.is_none() {
        return Ok(state.clone());
    }
    let Some(evolve) = def_view
        .evolve
        .as_ref()
        .and_then(|h| h.pick(tag, name, folding.route))
    else {
        return Ok(state.clone());
    };
    let what = || {
        format!(
            "{}.evolve({})",
            def_view.name,
            tag.unwrap_or("an untagged event")
        )
    };
    let args: Array = [state.to_js(), folding.event.to_js(), context(def, folding)?]
        .iter()
        .collect();
    match Reflect::apply(&evolve, &JsValue::UNDEFINED, &args) {
        Err(error) => Err(threw(&format!("{} threw", what()), &error)),
        Ok(next) => snapshot(&next, what),
    }
}

/// What a view emits for one event and route, upstream's rule: an undeclared
/// view emits each event it evolves; a declared one, what its emit handler
/// answers, or the event itself when it declares it.
pub fn view_emit(
    def: &ModelDef,
    view: usize,
    folding: &Folding<'_>,
    before: &JsVal,
    after: &JsVal,
) -> Result<Vec<JsVal>, Fault> {
    let name = def.source_name(folding.source);
    let def_view = &def.views[view];
    let tag = folding.event.tag();
    let evolved = def_view.initial.is_some()
        && def_view
            .evolve
            .as_ref()
            .is_some_and(|h| h.pick(tag, name, folding.route).is_some());
    let Some(declared) = &def_view.events else {
        return Ok(if evolved {
            vec![folding.event.clone()]
        } else {
            Vec::new()
        });
    };
    let Some(emit) = def_view
        .emit
        .as_ref()
        .and_then(|h| h.pick(tag, name, folding.route))
    else {
        let listed = tag.is_some_and(|tag| declared.iter().any(|known| known == tag));
        return Ok(if listed {
            vec![folding.event.clone()]
        } else {
            Vec::new()
        });
    };
    let what = || {
        format!(
            "{}.emit({})",
            def_view.name,
            tag.unwrap_or("an untagged event")
        )
    };
    let stateful = |state: &JsVal| {
        if def_view.initial.is_some() {
            state.to_js()
        } else {
            JsValue::NULL
        }
    };
    let cx = context(def, folding)?;
    let _ = Reflect::set(&cx, &"before".into(), &stateful(before));
    let _ = Reflect::set(&cx, &"after".into(), &stateful(after));
    let args: Array = [folding.event.to_js(), cx].iter().collect();
    let answer = Reflect::apply(&emit, &JsValue::UNDEFINED, &args)
        .map_err(|error| threw(&format!("{} threw", what()), &error))?;
    let answers: Vec<JsValue> = if Array::is_array(&answer) {
        Array::from(&answer).iter().collect()
    } else {
        vec![answer]
    };
    answers
        .iter()
        .filter(|out| !(out.is_undefined() || out.is_null()))
        .map(|out| snapshot(out, what))
        .collect()
}
