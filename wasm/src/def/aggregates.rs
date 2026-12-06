//! The aggregates, and the commands each takes.

use super::{Callback, unique};
use crate::js::{self, get, invalid};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Name;
use js_sys::{Function, Object};
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsValue};

/// A command an aggregate decides: its name, and what it declares it
/// decides (upstream's command `events` and `rejects`, by tag; any when `None`).
pub struct CommandDef {
    pub name: Name,
    pub events: Option<Vec<String>>,
    pub rejects: Option<Vec<String>>,
}

/// The tags an optional list names, under `field` of `value`.
pub(super) fn optional_tags(
    value: &JsValue,
    field: &str,
    what: &str,
) -> Result<Option<Vec<String>>, JsValue> {
    let tags = get(value, field);
    if tags.is_undefined() {
        Ok(None)
    } else {
        js::strings(&tags, &format!("{what}.{field}")).map(Some)
    }
}

/// A command as `commands` lists it: its name, or `{name, events?, rejects?}`.
fn command_def(listed: &JsValue, what: &str) -> Result<CommandDef, JsValue> {
    if let Some(name) = listed.as_string() {
        return Ok(CommandDef {
            name: Name::from(name),
            events: None,
            rejects: None,
        });
    }
    let name = js::string(
        &get(listed, "name"),
        &format!("{what}: a command's name, or {{name, events, rejects}}"),
    )?;
    let what = format!("{what}.{name}");
    Ok(CommandDef {
        events: optional_tags(listed, "events", &what)?,
        rejects: optional_tags(listed, "rejects", &what)?,
        name: Name::from(name),
    })
}

pub struct AggregateDef {
    pub name: Name,
    /// The commands it decides, in the order it lists them.
    pub commands: Vec<CommandDef>,
    pub initial: JsVal,
    pub key_of: Function,
    pub decide: Callback,
    pub evolve: Callback,
    pub reply: Option<Callback>,
    /// `(name, holds)`: what no state of it may be, `holds(state)` truthy when it is not.
    /// The runtime looks at them after every commit, but a story fails only
    /// on a rewrite that breaks one, as upstream's kernel refuses it.
    pub invariants: Vec<(Name, Function)>,
    /// The tags of the events it may record; any when `None`.
    pub events: Option<Vec<String>>,
}

/// A model's aggregates, and which of them takes each command.
pub(super) struct Aggregates {
    pub(super) aggregates: Vec<AggregateDef>,
    /// Each command's aggregate, by the command's name.
    pub(super) commands: HashMap<String, (usize, Name)>,
}

/// The aggregates, and the commands each takes.
pub(super) fn read_aggregates(def: &JsValue) -> Result<Aggregates, JsValue> {
    let aggregate_defs = js::list(&get(def, "aggregates"), "aggregates")?;
    let mut aggregates = Vec::new();
    let mut commands = HashMap::new();
    for (index, a) in aggregate_defs.iter().enumerate() {
        let aggregate = Name::from(js::string(&get(a, "name"), "an aggregate's name")?);
        let what = |field: &str| format!("{aggregate}.{field}");
        let mut decides = Vec::new();
        for listed in js::list(&get(a, "commands"), &what("commands"))? {
            let command = command_def(&listed, &what("commands"))?;
            let name = command.name.clone();
            if let Some((other, _)) = commands.insert(name.to_string(), (index, name.clone())) {
                return Err(invalid(format!(
                    "two aggregates take the command {name}: {} and {aggregate}",
                    aggregates
                        .get(other)
                        .map_or(&aggregate, |other: &AggregateDef| &other.name)
                )));
            }
            decides.push(command);
        }
        let decide = Callback::read(&get(a, "decide"), &what("decide"))?;
        let reply = get(a, "reply");
        let mut invariants = Vec::new();
        let rules = get(a, "invariants");
        if !rules.is_undefined() {
            if !rules.is_object() {
                return Err(invalid(format!(
                    "{} must be an object of functions by name",
                    what("invariants")
                )));
            }
            for rule in Object::keys(rules.unchecked_ref::<Object>()).iter() {
                let rule = js::string(&rule, "an invariant's name")?;
                let holds =
                    js::function(&get(&rules, &rule), &what(&format!("invariants.{rule}")))?;
                invariants.push((Name::from(rule), holds));
            }
        }
        aggregates.push(AggregateDef {
            name: aggregate.clone(),
            commands: decides,
            initial: JsVal::from_js(&get(a, "initial"))?,
            key_of: js::function(&get(a, "keyOf"), &what("keyOf"))?,
            decide,
            evolve: Callback::read(&get(a, "evolve"), &what("evolve"))?,
            reply: if reply.is_undefined() {
                None
            } else {
                Some(Callback::read(&reply, &what("reply"))?)
            },
            invariants,
            events: optional_tags(a, "events", &aggregate)?,
        });
    }
    let names: Vec<Name> = aggregates.iter().map(|a| a.name.clone()).collect();
    unique(&names, "aggregates")?;
    Ok(Aggregates {
        aggregates,
        commands,
    })
}
