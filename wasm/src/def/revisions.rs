//! The rewrites and compactions, each of one aggregate.

use super::{Sources, unique};
use crate::js::{self, get};
use alchemy_domain_test::dynamic::Name;
use js_sys::Function;
use wasm_bindgen::JsValue;

/// A rewrite of one of the model's aggregates.
pub struct RewriteDef {
    pub name: Name,
    pub aggregate: usize,
    /// It removes the instance.
    pub delete: bool,
    /// `(event, input, envelope)` to the event as it is to be stored, or
    /// `null` to remove it; `None` keeps every event.
    pub events: Option<Function>,
    /// The tags of the events `events` is given (upstream's rewrite
    /// `events`, a handler per tag); `None`: every event.
    pub changes: Option<Vec<String>>,
}

/// A compaction of one of the model's aggregates.
pub struct CompactionDef {
    pub name: Name,
    pub aggregate: usize,
    /// `(state, {id, version})` to the roll-up's events.
    pub rollup: Function,
    /// `({id, stream, events: [{event, envelope}]})`: keeps what it replaces;
    /// a throw fails the compaction. `None` keeps nothing.
    pub archive: Option<Function>,
}

/// The rewrites, each of one aggregate.
pub(super) fn read_rewrites(def: &JsValue, sources: &Sources) -> Result<Vec<RewriteDef>, JsValue> {
    let mut rewrites = Vec::new();
    for r in js::list(&get(def, "rewrites"), "rewrites")? {
        let rewrite = Name::from(js::string(&get(&r, "name"), "a rewrite's name")?);
        let what = |field: &str| format!("{rewrite}.{field}");
        rewrites.push(RewriteDef {
            name: rewrite.clone(),
            aggregate: sources.aggregate(&get(&r, "aggregate"), &what("aggregate"))?,
            delete: get(&r, "delete").is_truthy(),
            events: js::optional_function(&get(&r, "events"), &what("events"))?,
            changes: super::aggregates::optional_tags(&r, "changes", &rewrite)?,
        });
    }
    unique(
        &rewrites.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
        "rewrites",
    )?;
    Ok(rewrites)
}

/// The compactions, each of one aggregate.
pub(super) fn read_compactions(
    def: &JsValue,
    sources: &Sources,
) -> Result<Vec<CompactionDef>, JsValue> {
    let mut compactions = Vec::new();
    for c in js::list(&get(def, "compactions"), "compactions")? {
        let compaction = Name::from(js::string(&get(&c, "name"), "a compaction's name")?);
        let what = |field: &str| format!("{compaction}.{field}");
        compactions.push(CompactionDef {
            name: compaction.clone(),
            aggregate: sources.aggregate(&get(&c, "aggregate"), &what("aggregate"))?,
            rollup: js::function(&get(&c, "rollup"), &what("rollup"))?,
            archive: js::optional_function(&get(&c, "archive"), &what("archive"))?,
        });
    }
    unique(
        &compactions
            .iter()
            .map(|c| c.name.clone())
            .collect::<Vec<_>>(),
        "compactions",
    )?;
    Ok(compactions)
}
