//! One run's handlers on the JavaScript side: what the definition's `build`
//! made for one run of the model (one order a story explores), so that no run
//! sees what another's handlers hold, as upstream builds a story's Layer per
//! order (Story.ts).

use crate::def::ModelDef;
use crate::js::{self, callback_error};
use alchemy_domain_test::dynamic::Fault;
use alchemy_domain_test::model::Resources;
use std::rc::Rc;
use wasm_bindgen::JsValue;

/// The run's value from `build`, which the policies, projections, queries,
/// sagas and compactions of one run share and are each given with every
/// call: `undefined` for a model without `build`.
pub(crate) struct RunHandle {
    value: JsValue,
}

impl RunHandle {
    /// The run's handle, from its resources: the first handler a run builds
    /// calls `build`, and the run hands what it made to `release` when it
    /// ends.
    ///
    /// # Errors
    /// `build` threw: the run halts with that.
    pub(crate) fn of(def: &ModelDef, resources: &mut Resources) -> Result<Rc<RunHandle>, Fault> {
        if let Some(run) = resources.get::<RunHandle>() {
            return Ok(run);
        }
        let value = match &def.build {
            None => JsValue::UNDEFINED,
            Some(build) => build
                .call0(&JsValue::UNDEFINED)
                .map_err(|error| js::fault(callback_error("build threw", &error)))?,
        };
        let run = resources.shared_with(|| RunHandle { value });
        if let Some(release) = def.release.clone() {
            let built = run.value.clone();
            resources.on_release(move || {
                release
                    .call1(&JsValue::UNDEFINED, &built)
                    .map(drop)
                    .map_err(|error| js::fault(callback_error("release threw", &error)))
            });
        }
        Ok(run)
    }

    /// What `build` made for this run.
    pub(crate) fn value(&self) -> &JsValue {
        &self.value
    }
}
