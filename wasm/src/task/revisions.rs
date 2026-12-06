//! Rewrites and compactions a handler runs on an instance.

use super::fx::Revision;
use crate::def::ModelDef;
use crate::js::invalid;
use crate::shapes::{self, failed, ok};
use alchemy_domain_test::dynamic::{DynEffects, StreamRef, Val};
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
            let at = def.aggregate(&aggregate)?;
            let rewrite = &def.rewrites[def.rewrite(&rewrite)?];
            if rewrite.aggregate != at {
                return Err(invalid(format!(
                    "{} does not rewrite {aggregate}",
                    rewrite.name
                )));
            }
            let stream = StreamRef::aggregate(def.aggregates[at].name.clone(), id);
            let done = cx
                .rewrite_on(&stream, &rewrite.name, Val::new(input), options)
                .await;
            match done {
                Ok(receipt) => ok(shapes::rewrite_receipt(&receipt)),
                Err(broken) => failed(shapes::invariant_broken(&broken)),
            }
        }
        Revision::Compact {
            aggregate,
            id,
            compaction,
        } => {
            let at = def.aggregate(&aggregate)?;
            let compaction = &def.compactions[def.compaction(&compaction)?];
            if compaction.aggregate != at {
                return Err(invalid(format!(
                    "{} does not compact {aggregate}",
                    compaction.name
                )));
            }
            let stream = StreamRef::aggregate(def.aggregates[at].name.clone(), id);
            let done = cx.compact_on(&stream, &compaction.name).await;
            match done {
                Ok(receipt) => ok(shapes::compact_receipt(&receipt)),
                Err(lossy) => failed(shapes::compaction_lossy(&lossy)),
            }
        }
    })
}
