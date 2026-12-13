//! Steps that revise recorded events: `Rewrite` and `Compact`. Whether the
//! model lists the rewrite or the compaction for the instance's aggregate is
//! the runtime's to say, as the step runs.

use super::{instance, text, value};
use crate::block::Name;
use crate::dynamic::Val;
use crate::story::DynStory;
use crate::wasm::def::ModelDef;
use wasm_bindgen::JsValue;

/// A `Rewrite` step: a rewrite run on one instance.
pub(super) fn rewrite(
    def: &ModelDef,
    story: DynStory,
    step: &JsValue,
) -> Result<DynStory, JsValue> {
    let stream = instance(def, step)?;
    let rewrite = Name::from(text(step, "rewrite")?);
    let input = value(step, "input")?;
    Ok(story.rewrite(&stream, rewrite, Val::new(input)))
}

/// A `Compact` step: a compaction run on one instance.
pub(super) fn compact(
    def: &ModelDef,
    story: DynStory,
    step: &JsValue,
) -> Result<DynStory, JsValue> {
    let stream = instance(def, step)?;
    Ok(story.compact(&stream, Name::from(text(step, "compaction")?)))
}
