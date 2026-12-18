use super::threw;
use crate::dynamic::Fault;
use crate::wasm::def::ModelDef;
use crate::wasm::value::JsVal;
use wasm_bindgen::JsValue;

/// Whether a policy reacts to an event: its tag is in `on`, and `reactsTo` holds.
pub(crate) fn reacting(def: &ModelDef, policy: usize, event: &JsVal) -> Result<bool, Fault> {
    let policy = &def.policies[policy];
    let Some(reacts_to) = &policy.reacts_to else {
        return Ok(true);
    };
    reacts_to
        .call1(&JsValue::UNDEFINED, &event.to_js())
        .map(|answer| answer.is_truthy())
        .map_err(|error| threw(&format!("{}.reactsTo threw", policy.name), &error))
}
