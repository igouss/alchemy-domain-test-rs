//! The sagas.

use crate::js::{self, get};
use alchemy_domain_test::dynamic::Name;
use js_sys::Function;
use wasm_bindgen::JsValue;

pub struct SagaDef {
    pub name: Name,
    pub run: Function,
    /// `run` records each run's span and count itself (`observesRuns`).
    pub observes_runs: bool,
}

/// The sagas.
pub(super) fn read_sagas(def: &JsValue) -> Result<Vec<SagaDef>, JsValue> {
    let mut sagas = Vec::new();
    for s in js::list(&get(def, "sagas"), "sagas")? {
        let saga = Name::from(js::string(&get(&s, "name"), "a saga's name")?);
        sagas.push(SagaDef {
            name: saga.clone(),
            run: js::function(&get(&s, "run"), &format!("{saga}.run"))?,
            observes_runs: js::flag(&get(&s, "observesRuns"), &format!("{saga}.observesRuns"))?,
        });
    }
    Ok(sagas)
}
