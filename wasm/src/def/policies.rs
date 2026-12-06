//! The policies.

use super::{Handlers, SourceDef, Sources, tags, unique};
use crate::js::{self, get};
use alchemy_domain_test::dynamic::Name;
use js_sys::Function;
use wasm_bindgen::JsValue;

pub struct PolicyDef {
    pub name: Name,
    /// Its sources: one key space across them, when it is keyed.
    pub from: Vec<SourceDef>,
    /// The tags of the events it reacts to; every event when `None`.
    pub on: Option<Vec<String>>,
    pub reacts_to: Option<Function>,
    /// The keys (and routes) a trigger goes to, as a view's `keyOf`; the
    /// source's id without an entry for it.
    pub key_of: Option<Handlers>,
    pub react: Function,
}

/// The policies.
pub(super) fn read_policies(def: &JsValue, sources: &Sources) -> Result<Vec<PolicyDef>, JsValue> {
    let mut policies = Vec::new();
    for p in js::list(&get(def, "policies"), "policies")? {
        let policy = Name::from(js::string(&get(&p, "name"), "a policy's name")?);
        let what = |field: &str| format!("{policy}.{field}");
        let from = sources.list(
            &get(&p, "from"),
            &what("from"),
            &format!("the policy {policy} reacts to"),
        )?;
        policies.push(PolicyDef {
            name: policy.clone(),
            from,
            on: tags(&get(&p, "on"), &what("on"))?,
            reacts_to: js::optional_function(&get(&p, "reactsTo"), &what("reactsTo"))?,
            key_of: Handlers::read(&get(&p, "keyOf"), &what("keyOf"))?,
            react: js::function(&get(&p, "react"), &what("react"))?,
        });
    }
    unique(
        &policies.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        "policies",
    )?;
    Ok(policies)
}
