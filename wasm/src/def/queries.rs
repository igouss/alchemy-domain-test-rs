//! The queries.

use super::unique;
use crate::js::{self, get, invalid};
use alchemy_domain_test::dynamic::{Name, Wait};
use js_sys::Function;
use wasm_bindgen::JsValue;

/// A query: whether it is paged, its page sizes per run, and its handler.
pub struct QueryDef {
    pub name: Name,
    /// It answers a page of rows at a time (upstream's `paged`).
    pub paged: bool,
    /// A paged query's `(run)` to its page sizes in that run, `{default, max}`;
    /// `None`: upstream's defaults.
    pub take: Option<Function>,
    /// `(input, page, cx, run)` to `{ok: true, value}` or `{ok: false, error}`.
    pub handle: Function,
    /// What it waits for (upstream's `waitsFor`): checked, as nothing waits here.
    pub waits_for: Vec<Wait>,
}

/// One read a query waits for: `{projection}`, `{view}` or `{stream}`, by name.
fn wait(read: &JsValue, what: &str) -> Result<Wait, JsValue> {
    let named = |kind: &str| -> Result<Option<Name>, JsValue> {
        let name = get(read, kind);
        if name.is_undefined() {
            return Ok(None);
        }
        Ok(Some(Name::from(js::string(
            &name,
            &format!("{what}.{kind}"),
        )?)))
    };
    match (named("projection")?, named("view")?, named("stream")?) {
        (Some(name), None, None) => Ok(Wait::Projection(name)),
        (None, Some(name), None) => Ok(Wait::View(name)),
        (None, None, Some(name)) => Ok(Wait::Stream(name)),
        _ => Err(invalid(format!(
            "{what} must be one of {{projection}}, {{view}} or {{stream}}, not {}",
            js::describe(read)
        ))),
    }
}

/// The queries.
pub(super) fn read_queries(def: &JsValue) -> Result<Vec<QueryDef>, JsValue> {
    let mut queries = Vec::new();
    for q in js::list(&get(def, "queries"), "queries")? {
        let query = Name::from(js::string(&get(&q, "name"), "a query's name")?);
        let what = |field: &str| format!("{query}.{field}");
        let paged = get(&q, "paged");
        let paged = if paged.is_undefined() {
            false
        } else {
            paged.as_bool().ok_or_else(|| {
                invalid(format!(
                    "{} must be a boolean, not {}",
                    what("paged"),
                    js::describe(&paged)
                ))
            })?
        };
        let take = js::optional_function(&get(&q, "take"), &what("take"))?;
        if take.is_some() && !paged {
            return Err(invalid(format!(
                "{}: {query} is not a paged query",
                what("take")
            )));
        }
        let waits_for = js::list(&get(&q, "waitsFor"), &what("waitsFor"))?
            .iter()
            .enumerate()
            .map(|(at, read)| wait(read, &format!("{}[{at}]", what("waitsFor"))))
            .collect::<Result<_, _>>()?;
        queries.push(QueryDef {
            name: query.clone(),
            paged,
            take,
            handle: js::function(&get(&q, "handle"), &what("handle"))?,
            waits_for,
        });
    }
    unique(
        &queries.iter().map(|q| q.name.clone()).collect::<Vec<_>>(),
        "queries",
    )?;
    Ok(queries)
}
