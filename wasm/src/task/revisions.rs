//! Rewrites and compactions a handler runs on an instance. Whether the model
//! lists the rewrite or the compaction for the aggregate is the runtime's to
//! say: the task dies when it does not.

use super::fx::Revision;
use crate::def::ModelDef;
use crate::shapes::{self, failed, ok};
use alchemy_domain_test::dynamic::{DynEffects, Name, Val};
use alchemy_domain_test::effects::Effects;
use wasm_bindgen::prelude::*;

/// `fx.rewrite` and `fx.compact`.
pub(super) async fn revise(
    def: &ModelDef,
    cx: &Effects,
    effect: Revision,
) -> Result<JsValue, JsValue> {
    Ok(match effect {
        Revision::Rewrite {
            aggregate,
            id,
            rewrite,
            input,
            options,
        } => {
            let stream = def.instance(&aggregate, id)?;
            let done = cx
                .rewrite_on(&stream, &Name::from(rewrite), Val::new(input), options)
                .await;
            match done {
                Ok(receipt) => ok(shapes::rewrite_receipt(&receipt)?),
                Err(broken) => failed(shapes::invariant_broken(&broken)),
            }
        }
        Revision::Compact {
            aggregate,
            id,
            compaction,
        } => {
            let stream = def.instance(&aggregate, id)?;
            let done = cx.compact_on(&stream, &Name::from(compaction)).await;
            match done {
                Ok(receipt) => ok(shapes::compact_receipt(&receipt)?),
                Err(lossy) => failed(shapes::compaction_lossy(&lossy)),
            }
        }
    })
}
