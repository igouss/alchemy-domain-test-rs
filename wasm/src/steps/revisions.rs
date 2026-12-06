//! Steps that revise recorded events: `Rewrite` and `Compact`. Whether the
//! model lists the rewrite or the compaction for the instance's aggregate is
//! the runtime's to say, as the step runs.

use super::{instance, text, value};
use crate::def::ModelDef;
use alchemy_domain_test::dynamic::{DynScenario, Name, Val};
use wasm_bindgen::JsValue;

/// A `Rewrite` step: a rewrite run on one instance.
pub(super) fn rewrite(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let stream = instance(def, step)?;
    let rewrite = Name::from(text(step, "rewrite")?);
    let input = value(step, "input")?;
    Ok(sc.rewrite(&stream, rewrite, Val::new(input)))
}

/// A `Compact` step: a compaction run on one instance.
pub(super) fn compact(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let stream = instance(def, step)?;
    Ok(sc.compact(&stream, Name::from(text(step, "compaction")?)))
}
