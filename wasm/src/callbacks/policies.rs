//! A policy's callbacks: which events it reacts to, and the keys of a trigger.

use super::keys::{Keyed, routed_keys};
use super::threw;
use crate::def::ModelDef;
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Fault;
use alchemy_domain_test::view::To;
use wasm_bindgen::JsValue;

/// The keys (and routes) a policy's `keyOf` sends a trigger to, as a
/// view's do. `state` is a view source's state after the event.
pub(crate) fn policy_keys(
    def: &ModelDef,
    policy: usize,
    keyed: &Keyed<'_>,
) -> Result<Vec<To>, Fault> {
    let policy = &def.policies[policy];
    routed_keys(&policy.name, policy.key_of.as_ref(), keyed)
}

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
