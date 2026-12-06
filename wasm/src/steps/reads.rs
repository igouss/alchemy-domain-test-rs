//! Steps that read what the model holds: `View`, `Emitted`, `Streamed` and `Query`.

use super::{check, partial, text, value};
use crate::def::ModelDef;
use crate::js::{self, get, has, invalid};
use crate::shapes;
use crate::value::JsVal;
use alchemy_domain_test::dynamic::{Check, DynScenario, EmissionVal, Val};
use wasm_bindgen::JsValue;

/// A `View` step: a view key's state, or that it has none.
pub(super) fn view(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let view = def.views[def.view(&text(step, "view")?)?].name.clone();
    let key = js::key(&get(step, "key"), "key")?;
    Ok(if get(step, "none").is_truthy() {
        sc.view_none(view, &key)
    } else {
        sc.view(view, &key, check(step)?)
    })
}

/// An `Emitted` step: the events a view key emitted, or a check of them.
pub(super) fn emitted(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let view = def.views[def.view(&text(step, "view")?)?].name.clone();
    let key = js::key(&get(step, "key"), "key")?;
    Ok(if has(step, "check") {
        let check = js::function(&get(step, "check"), "check")?;
        sc.emitted_is(view, &key, move |entries: &[EmissionVal]| {
            let entry = |entry: &EmissionVal| {
                let event = entry.event.downcast_ref::<JsVal>()?;
                let state = entry.state.downcast_ref::<JsVal>()?;
                Some(js::object(&[
                    ("event", event.to_js()),
                    ("state", state.to_js()),
                ]))
            };
            let Some(entries) = entries.iter().map(entry).collect::<Option<js_sys::Array>>() else {
                return false;
            };
            check
                .call1(&JsValue::UNDEFINED, &entries)
                .is_ok_and(|answer| answer.is_truthy())
        })
    } else {
        let events = js::list(&get(step, "events"), "events")?
            .iter()
            .map(|event| JsVal::from_js(event).map(partial))
            .collect::<Result<Vec<_>, _>>()?;
        sc.emitted(view, &key, events)
    })
}

/// A `Streamed` step: the next entries of a stream key.
pub(super) fn streamed(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    // Upstream compares the next entries with equality, not partially.
    let stream = def.streams[def.stream(&text(step, "stream")?)?]
        .name
        .clone();
    let key = js::key(&get(step, "key"), "key")?;
    let events = js::list(&get(step, "events"), "events")?
        .iter()
        .map(|event| JsVal::from_js(event).map(|event| Check::equals(Val::new(event))))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if events.is_empty() {
        sc.streamed_nothing(stream, &key)
    } else {
        sc.streamed(stream, &key, events)
    })
}

/// A `Query` step: `query, input, page`, and `rows` (a paged query's rows, each
/// matched partially), `partial` (a result, matched partially), `check` (a
/// function of the result: a throw fails the step with what it threw), or
/// none of them: the query refuses the caller.
pub(super) fn query(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let query = &def.queries[def.query(&text(step, "query")?)?];
    let name = query.name.clone();
    let input = Val::new(value(step, "input")?);
    let page = shapes::page(&get(step, "page"), "page")?;
    let paged = query.paged;
    let check = if has(step, "check") {
        Some(js::function(&get(step, "check"), "check")?)
    } else {
        None
    };
    Ok(if has(step, "rows") {
        if !paged {
            return Err(invalid(format!("rows: {name} is not a paged query")));
        }
        let rows = js::list(&get(step, "rows"), "rows")?
            .iter()
            .map(|row| JsVal::from_js(row).map(partial))
            .collect::<Result<Vec<_>, _>>()?;
        sc.query_rows::<JsVal>(name, input, page, rows)
    } else if has(step, "partial") {
        let expected = partial(value(step, "partial")?);
        if paged {
            return Err(invalid(format!(
                "partial: {name} is a paged query; give its rows"
            )));
        }
        sc.query(name, input, page, expected)
    } else if let Some(check) = check {
        sc.query_is(name, input, page, move |answer: &Val| {
            let given = shapes::answer(answer, paged).map_err(|fault| fault.to_string())?;
            check
                .call1(&JsValue::UNDEFINED, &given)
                .map(drop)
                .map_err(|error| js::describe(&error))
        })
    } else {
        sc.query_rejected(name, input, page)
    })
}
