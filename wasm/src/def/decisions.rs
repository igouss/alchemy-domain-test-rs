//! The decisions, the aggregates each reads, and the instances a command involves.

use super::aggregates::optional_tags;
use super::{AggregateDef, ModelDef, unique};
use crate::js::{self, get, invalid};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Name;
use js_sys::Function;
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsValue};

/// A decision: the command it decides (its name), the aggregates it reads by
/// name, and its callbacks.
pub struct DecisionDef {
    pub name: Name,
    /// `(name, aggregate)`, in the order `reads` lists them.
    pub reads: Vec<(String, usize)>,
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

/// The instances a decision's command involves.
#[derive(Clone)]
pub struct DecisionKeys {
    /// `(read, id)` for each id its `keyOf` gives, in the order `reads` names them.
    pub ids: Vec<(usize, String)>,
    /// Per read, whether `keyOf` gave it an array.
    pub many: Vec<bool>,
}

impl ModelDef {
    /// The instances a decision's command involves.
    pub fn decision_keys(&self, at: usize, command: &JsVal) -> Result<DecisionKeys, JsValue> {
        let def = &self.decisions[at];
        let what = format!("{}.keyOf", def.name);
        let keys = def
            .key_of
            .call1(&JsValue::UNDEFINED, &command.to_js())
            .map_err(|error| js::callback_error(&format!("{what} threw"), &error))?;
        let mut found = Vec::new();
        let mut many = Vec::new();
        for (read, (name, _)) in def.reads.iter().enumerate() {
            let ids = get(&keys, name);
            many.push(js_sys::Array::is_array(&ids));
            if js_sys::Array::is_array(&ids) {
                for id in js_sys::Array::from(&ids).iter() {
                    found.push((read, js::key(&id, &format!("{what}.{name}"))?));
                }
            } else {
                found.push((read, js::key(&ids, &format!("{what}.{name}"))?));
            }
        }
        Ok(DecisionKeys { ids: found, many })
    }
}

/// The decisions, and the aggregates each reads.
pub(super) fn read_decisions(
    def: &JsValue,
    aggregates: &[AggregateDef],
    commands: &HashMap<String, (usize, Name)>,
) -> Result<Vec<DecisionDef>, JsValue> {
    let mut decisions = Vec::new();
    for d in js::list(&get(def, "decisions"), "decisions")? {
        let decision = Name::from(js::string(&get(&d, "name"), "a decision's name")?);
        let what = |field: &str| format!("{decision}.{field}");
        if let Some((other, _)) = commands.get(decision.as_str()) {
            return Err(invalid(format!(
                "the decision {decision} decides a command the aggregate {} takes",
                aggregates
                    .get(*other)
                    .map_or("?", |a: &AggregateDef| a.name.as_str())
            )));
        }
        let read_defs = get(&d, "reads");
        let mut reads = Vec::new();
        if !read_defs.is_object() {
            return Err(invalid(format!(
                "{}: give each aggregate it reads under a name",
                what("reads")
            )));
        }
        for key in js_sys::Object::keys(read_defs.unchecked_ref::<js_sys::Object>()).iter() {
            let key = key.as_string().unwrap_or_default();
            let aggregate = js::string(&get(&read_defs, &key), &what(&format!("reads.{key}")))?;
            let Some(at) = aggregates.iter().position(|a| a.name == aggregate.as_str()) else {
                return Err(invalid(format!(
                    "the decision {decision} reads {aggregate}, which is not an aggregate of the model"
                )));
            };
            reads.push((key, at));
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
    unique(
        &decisions.iter().map(|d| d.name.clone()).collect::<Vec<_>>(),
        "decisions",
    )?;
    Ok(decisions)
}
