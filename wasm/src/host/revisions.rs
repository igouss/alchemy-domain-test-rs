//! Rewrites and compactions through a host.

use super::JsHost;
use crate::js::{self, get, invalid};
use crate::shapes::{self, failed, ok};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Val;
use alchemy_domain_test::host::{CompactError, DynHost, NotRewritten, RewriteError};
use alchemy_domain_test::rewrite::RewriteReceipt;
use js_sys::Array;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_class = Host)]
impl JsHost {
    /// Run one of the model's rewrites on an instance, with its input
    /// (`{_tag, ...fields}`): `{ok: true, value: {stream, aggregate, id,
    /// rewriteId, changed}}`, or `{ok: false, error: {_tag: "InvariantBroken",
    /// aggregate, id, rewrite, invariant}}`. Every view and projection has
    /// followed it when it returns. `options`: `rewriteId` (a run under an
    /// id the instance has seen changes nothing and answers the first
    /// receipt; without one the host derives one), `parentSpan`.
    ///
    /// # Errors
    /// `INVALID`, `DEFECT` (a replacement the aggregate does not store), a
    /// callback's error.
    pub fn rewrite(
        &self,
        aggregate: &JsValue,
        id: &JsValue,
        rewrite: &JsValue,
        input: &JsValue,
        options: &JsValue,
    ) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let (at, stream) = self.instance(aggregate, id, "rewrite")?;
            let rewrite = &self.def.rewrites[self
                .def
                .rewrite(&js::string(rewrite, "rewrite's rewrite")?)?];
            if rewrite.aggregate != at {
                return Err(invalid(format!(
                    "{} does not rewrite {}",
                    rewrite.name, self.def.aggregates[at].name
                )));
            }
            let rewrite_options = shapes::rewrite_options(options, "rewrite")?;
            let input = Val::new(JsVal::from_js(input)?);
            let caller = self.caller(options, "rewrite")?;
            match host.rewrite_on(&stream, &rewrite.name, input, rewrite_options, &caller) {
                Ok(receipt) => Ok(ok(shapes::rewrite_receipt(&receipt))),
                Err(RewriteError::InvariantBroken(broken)) => {
                    Ok(failed(shapes::invariant_broken(&broken)))
                }
                Err(RewriteError::Defect(defect)) => Err(js::defect(defect)),
                Err(RewriteError::Faulted(fault)) => Err(js::error_of(&fault)),
            }
        })
    }

    /// Whether everything built from a rewritten instance reflects the
    /// rewrite (upstream's `rewritten`), given its receipt: `{ok: true}`, or
    /// `{ok: false, error}` with `{_tag: "NeverRan", stream, rewriteId}` or
    /// `{_tag: "Untaken", stream, rewriteId, failures}` (a view or a
    /// projection failed taking it; `failures` says how, as text).
    ///
    /// # Errors
    /// `INVALID`: not a receipt `rewrite` answered.
    pub fn rewritten(&self, receipt: &JsValue) -> Result<JsValue, JsValue> {
        let host = self.host()?;
        let (_, stream) = self.instance(
            &get(receipt, "aggregate"),
            &get(receipt, "id"),
            "the receipt",
        )?;
        let receipt = RewriteReceipt {
            stream,
            rewrite_id: js::string(&get(receipt, "rewriteId"), "the receipt's rewriteId")?,
            changed: js::count(&get(receipt, "changed"), "the receipt's changed")?,
        };
        Ok(match host.rewritten(&receipt) {
            Ok(()) => js::object(&[("ok", true.into())]),
            Err(NotRewritten::NeverRan { stream, rewrite_id }) => failed(js::object(&[
                ("_tag", "NeverRan".into()),
                ("stream", stream.to_string().into()),
                ("rewriteId", rewrite_id.into()),
            ])),
            Err(NotRewritten::Untaken {
                stream,
                rewrite_id,
                failures,
            }) => failed(js::object(&[
                ("_tag", "Untaken".into()),
                ("stream", stream.to_string().into()),
                ("rewriteId", rewrite_id.into()),
                (
                    "failures",
                    (failures.iter())
                        .map(|failure| JsValue::from(failure.to_string()))
                        .collect::<Array>()
                        .into(),
                ),
            ])),
        })
    }

    /// Compact an instance now with one of the model's compactions:
    /// `{ok: true, value: {stream, version, compacted}}`, or `{ok: false,
    /// error: {_tag: "CompactionLossy", aggregate, id, compaction}}`.
    /// `options`: `parentSpan`.
    ///
    /// # Errors
    /// `INVALID`, `DEFECT` (its roll-up is not the aggregate's to store, or
    /// its `archive` threw), a callback's error.
    pub fn compact(
        &self,
        aggregate: &JsValue,
        id: &JsValue,
        compaction: &JsValue,
        options: &JsValue,
    ) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let (at, stream) = self.instance(aggregate, id, "compact")?;
            let compaction = &self.def.compactions[self
                .def
                .compaction(&js::string(compaction, "compact's compaction")?)?];
            if compaction.aggregate != at {
                return Err(invalid(format!(
                    "{} does not compact {}",
                    compaction.name, self.def.aggregates[at].name
                )));
            }
            let caller = self.caller(options, "compact")?;
            match host.compact_on(&stream, &compaction.name, &caller) {
                Ok(receipt) => Ok(ok(shapes::compact_receipt(&receipt))),
                Err(CompactError::Lossy(lossy)) => Ok(failed(shapes::compaction_lossy(&lossy))),
                Err(CompactError::Defect(defect)) => Err(js::defect(defect)),
                Err(CompactError::Faulted(fault)) => Err(js::error_of(&fault)),
            }
        })
    }
}
