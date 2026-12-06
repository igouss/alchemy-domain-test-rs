//! Where a command goes: the aggregate that decides it, or a decision.

use super::{DecisionKeys, ModelDef};
use crate::js::{self, invalid};
use crate::value::{JsCommand, JsVal};
use js_sys::Reflect;
use wasm_bindgen::JsValue;

/// Where a command goes: the aggregate that decides it, or a decision with
/// the instances the command involves.
#[derive(Clone)]
pub enum Route {
    /// An aggregate decides it: the id its `keyOf` gives.
    Aggregate(String),
    /// A decision decides it: the instances it reads (see `decision_keys`).
    Decision(DecisionKeys),
}

impl ModelDef {
    /// A command, ready to send: its name, and where it goes, from its
    /// `_tag` and the `keyOf` of its aggregate (or of its decision: the
    /// instances it reads).
    pub fn command(&self, command: &JsVal) -> Result<JsCommand, JsValue> {
        let Some(tag) = command.tag() else {
            return Err(invalid(format!(
                "a command must be an object with a string _tag, not {command:?}"
            )));
        };
        if let Some(at) = self.decisions.iter().position(|d| d.name == tag) {
            let keys = self.decision_keys(at, command)?;
            return Ok(JsCommand {
                name: self.decisions[at].name.clone(),
                payload: command.clone(),
                route: Route::Decision(keys),
            });
        }
        let Some((aggregate, name)) = self.commands.get(tag) else {
            return Err(self.missing("command", tag));
        };
        let def = &self.aggregates[*aggregate];
        let target = Reflect::apply(
            &def.key_of,
            &JsValue::UNDEFINED,
            &std::iter::once(command.to_js()).collect(),
        )
        .map_err(|error| js::callback_error(&format!("{}.keyOf({tag}) threw", def.name), &error))?;
        let target = js::key(&target, &format!("{}.keyOf({tag})", def.name))?;
        Ok(JsCommand {
            name: name.clone(),
            payload: command.clone(),
            route: Route::Aggregate(target),
        })
    }
}
