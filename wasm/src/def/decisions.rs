//! The decisions, and the aggregates each reads.

use super::aggregates::optional_tags;
use crate::js::{self, get, invalid};
use alchemy_domain_test::dynamic::Name;
use js_sys::Function;
use wasm_bindgen::{JsCast, JsValue};

/// A decision: the command it decides (its name), the aggregates it reads by
/// name, and its callbacks.
pub(crate) struct DecisionDef {
    pub name: Name,
    /// `(name, aggregate)`, in the order `reads` lists them.
    pub reads: Vec<(String, Name)>,
    /// `command` to `{name: id | [ids]}`.
    pub key_of: Function,
    /// `(reads, command, cx)` to `[{stream, event}]` or a rejection.
    pub decide: Function,
    /// `(states, events)` to the reply.
    pub reply: Option<Function>,
    /// What its command declares it decides (upstream's `events` and
    /// `rejects`, by tag); any when `None`.
    pub events: Option<Vec<String>>,
    pub rejects: Option<Vec<String>>,
}

/// The decisions, and the aggregates each reads.
pub(super) fn read_decisions(def: &JsValue) -> Result<Vec<DecisionDef>, JsValue> {
    let mut decisions = Vec::new();
    for d in js::list(&get(def, "decisions"), "decisions")? {
        let decision = Name::from(js::string(&get(&d, "name"), "a decision's name")?);
        let what = |field: &str| format!("{decision}.{field}");
        let read_defs = get(&d, "reads");
        if !read_defs.is_object() {
            return Err(invalid(format!(
                "{}: give each aggregate it reads under a name",
                what("reads")
            )));
        }
        let mut reads = Vec::new();
        for key in js_sys::Object::keys(read_defs.unchecked_ref::<js_sys::Object>()).iter() {
            let key = key.as_string().unwrap_or_default();
            let aggregate = js::string(&get(&read_defs, &key), &what(&format!("reads.{key}")))?;
            reads.push((key, Name::from(aggregate)));
        }
        decisions.push(DecisionDef {
            name: decision.clone(),
            reads,
            key_of: js::function(&get(&d, "keyOf"), &what("keyOf"))?,
            decide: js::function(&get(&d, "decide"), &what("decide"))?,
            reply: js::optional_function(&get(&d, "reply"), &what("reply"))?,
            events: optional_tags(&d, "events", &decision)?,
            rejects: optional_tags(&d, "rejects", &decision)?,
        });
    }
    Ok(decisions)
}
