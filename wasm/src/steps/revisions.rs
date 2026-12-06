//! Steps that revise recorded events: `Rewrite` and `Compact`.

use super::{instance, text, value};
use crate::def::ModelDef;
use crate::js::invalid;
use alchemy_domain_test::dynamic::{DynScenario, Val};
use wasm_bindgen::JsValue;

/// A `Rewrite` step: a rewrite run on one instance.
pub(super) fn rewrite(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let (at, stream) = instance(def, step)?;
    let rewrite = &def.rewrites[def.rewrite(&text(step, "rewrite")?)?];
    if rewrite.aggregate != at {
        return Err(invalid(format!(
            "{} rewrites {}, not {}",
            rewrite.name, def.aggregates[rewrite.aggregate].name, def.aggregates[at].name
        )));
    }
    let input = value(step, "input")?;
    Ok(sc.rewrite(&stream, rewrite.name.clone(), Val::new(input)))
}

/// A `Compact` step: a compaction run on one instance.
pub(super) fn compact(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let (at, stream) = instance(def, step)?;
    let compaction = &def.compactions[def.compaction(&text(step, "compaction")?)?];
    if compaction.aggregate != at {
        return Err(invalid(format!(
            "{} compacts {}, not {}",
            compaction.name, def.aggregates[compaction.aggregate].name, def.aggregates[at].name
        )));
    }
    Ok(sc.compact(&stream, compaction.name.clone()))
}
