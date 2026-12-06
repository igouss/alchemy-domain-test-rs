//! A query's callbacks: its page sizes, its handler, and a page of its answer.

use super::{services, threw};
use crate::def::ModelDef;
use crate::js::{self, invalid};
use crate::run_handle::RunHandle;
use crate::sealed;
use crate::telemetry;
use crate::value::JsVal;
use alchemy_domain_test::dynamic::{Fault, Val};
use alchemy_domain_test::message::{Defect, Exit};
use alchemy_domain_test::query::{Ask, Page, PageRequest, Take};
use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;

/// A paged query's page sizes in one run: what its `take` answers for the
/// run, upstream's defaults for what it does not say.
pub fn take(def: &ModelDef, query: usize, run: &RunHandle) -> Result<Take, Fault> {
    let query_def = &def.queries[query];
    let Some(take) = &query_def.take else {
        return Ok(Take::DEFAULT);
    };
    let what = format!("{}.take", query_def.name);
    let answer = take
        .call1(&JsValue::UNDEFINED, run.value())
        .map_err(|error| threw(&format!("{what} threw"), &error))?;
    if answer.is_undefined() {
        return Ok(Take::DEFAULT);
    }
    if !answer.is_object() {
        return Err(js::fault(invalid(format!(
            "{what} answered {}, not {{ default, max }}",
            js::describe(&answer)
        ))));
    }
    let size = |field: &str, fallback: u32| -> Result<u32, Fault> {
        let value = js::get(&answer, field);
        if value.is_undefined() {
            return Ok(fallback);
        }
        let what = format!("{what}'s {field}");
        let n = js::number(&value, &what).map_err(js::fault)?;
        js::page_size(n, &what).map_err(js::fault)
    };
    Ok(Take {
        default: size("default", Take::DEFAULT.default)?,
        max: size("max", Take::DEFAULT.max)?,
    })
}

/// A query's handler on one request: its answer, its rejection, or its defect.
pub fn ask(
    def: &ModelDef,
    query: usize,
    run: &RunHandle,
    input: &JsVal,
    page: Option<&PageRequest>,
    ask: &Ask<'_>,
) -> Result<Exit<JsVal, JsVal>, Fault> {
    let query_def = &def.queries[query];
    let page = page.map_or(JsValue::UNDEFINED, |page| {
        js::object(&[
            (
                "after",
                page.after
                    .as_deref()
                    .map_or(JsValue::UNDEFINED, JsValue::from),
            ),
            ("take", JsValue::from(page.take)),
        ])
    });
    let cx = ask_context(def, ask)?;
    let args = Array::of4(&input.to_js(), &page, &cx, run.value());
    let answer = match query_def.handle.apply(&JsValue::UNDEFINED, &args) {
        Ok(answer) => answer,
        Err(error) => return Ok(Exit::Die(js::describe(&error).into())),
    };
    match crate::task::result_of(&answer) {
        Ok(Ok(value)) => Ok(Exit::Success(value)),
        Ok(Err(rejection)) => Ok(Exit::Failure(rejection)),
        Err(problem) => Err(js::fault(invalid(format!(
            "{}.handle answered {problem}",
            query_def.name
        )))),
    }
}

/// A paged query's answer, `{entries, cursor}`, as a page.
pub fn page_of(def: &ModelDef, query: usize, answer: &JsVal) -> Result<Page<JsVal>, Defect> {
    let what = format!("{}.handle", def.queries[query].name);
    let answer = answer.to_js();
    let entries = js::list(&js::get(&answer, "entries"), &format!("{what}'s entries"))
        .map_err(|error| Defect::new(js::describe(&error)))?
        .iter()
        .map(|row| JsVal::from_js(row).map_err(|error| Defect::new(js::describe(&error))))
        .collect::<Result<Vec<_>, _>>()?;
    let cursor = js::get(&answer, "cursor");
    let cursor = if cursor.is_undefined() || cursor.is_null() {
        None
    } else {
        Some(cursor.as_string().ok_or_else(|| {
            Defect::new(format!(
                "{what}'s cursor is {}, not a string or null",
                js::describe(&cursor)
            ))
        })?)
    };
    Ok(Page { entries, cursor })
}

/// What a query's handler reads besides its input and page: `{now, services,
/// views, states, open, span}`, the services the story provided by key, every
/// view key's and aggregate instance's state as the model stands, by name,
/// `open(sealed)` to open a sealed value with the story's vault (as `fx.open`),
/// and the query span's context (`undefined` when nothing records spans).
fn ask_context(def: &ModelDef, ask: &Ask<'_>) -> Result<JsValue, Fault> {
    let set = |object: &Object, key: &str, value: &JsValue| {
        let _ = Reflect::set(object, &key.into(), value);
    };
    let views = Object::new();
    for view in &def.views {
        let keys = states_by_key(ask.world().view_states(&view.name));
        set(&views, &view.name, &keys);
    }
    let states = Object::new();
    for aggregate in &def.aggregates {
        let ids = states_by_key(ask.world().aggregate_states(&aggregate.name));
        set(&states, &aggregate.name, &ids);
    }
    let vault = ask.world().vault().clone();
    let open =
        Closure::<dyn Fn(JsValue) -> Result<JsValue, JsValue>>::new(move |value: JsValue| {
            sealed::open(|sealed| vault.open(sealed), &value)
        });
    Ok(js::object(&[
        ("now", js::int(ask.now().millis()).map_err(js::fault)?),
        ("services", services(def, |key| ask.service(key))),
        ("views", views.into()),
        ("states", states.into()),
        ("open", open.into_js_value()),
        ("span", telemetry::context_js(ask.span())),
    ]))
}

/// States by key (a view's keys, or an aggregate's instances), as an object.
fn states_by_key<'a>(states: impl Iterator<Item = (&'a str, &'a Val)>) -> JsValue {
    let found = Object::new();
    for (key, state) in states {
        if let Some(state) = state.downcast_ref::<JsVal>() {
            let _ = Reflect::set(&found, &key.into(), &state.to_js());
        }
    }
    found.into()
}
