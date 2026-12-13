//! Steps about sagas: `Start`, `Signal` and `Saga`.

use super::{text, value};
use crate::block::Name;
use crate::dynamic::Val;
use crate::message::Defect;
use crate::saga::{SagaExpected, SagaStatus};
use crate::story::DynStory;
use crate::wasm::def::ModelDef;
use crate::wasm::js::{self, get, has, not_ported};
use wasm_bindgen::JsValue;

/// The saga run a step names: `saga` and `key`.
fn saga_run(def: &ModelDef, step: &JsValue) -> Result<(Name, String), JsValue> {
    let saga = def.saga(&text(step, "saga")?)?.name.clone();
    Ok((saga, js::key(&get(step, "key"), "key")?))
}

/// A `Start` step: a saga run started under a key.
pub(super) fn start(def: &ModelDef, story: DynStory, step: &JsValue) -> Result<DynStory, JsValue> {
    let (saga, key) = saga_run(def, step)?;
    let input = value(step, "input")?;
    Ok(story.start(saga, &key, Val::new(input)))
}

/// A `Signal` step: a signal sent to a saga run.
pub(super) fn signal(def: &ModelDef, story: DynStory, step: &JsValue) -> Result<DynStory, JsValue> {
    let (saga, key) = saga_run(def, step)?;
    let signal = text(step, "signal")?;
    let given = value(step, "value")?;
    Ok(story.signal(saga, &key, signal, Val::new(given)))
}

/// A `Saga` step: a saga run's status.
pub(super) fn saga(def: &ModelDef, story: DynStory, step: &JsValue) -> Result<DynStory, JsValue> {
    let (saga, key) = saga_run(def, step)?;
    let expected = get(step, "expected");
    let expected_value = |key: &str| value(&expected, key).map(Val::new);
    let status = match js::string(&get(&expected, "_tag"), "expected._tag")?.as_str() {
        "NotStarted" => SagaStatus::NotStarted.into(),
        "Running" => SagaStatus::Running.into(),
        "Interrupted" => SagaStatus::Interrupted.into(),
        "Completed" => SagaStatus::Completed(expected_value("result")?).into(),
        "Rejected" => SagaStatus::Rejected(expected_value("rejection")?).into(),
        // With a defect, the run's must read the same (as String(defect) reads).
        "Died" if has(&expected, "defect") => {
            let defect = js::describe(&get(&expected, "defect"));
            SagaStatus::Died(Defect::new(defect)).into()
        }
        "Died" => SagaExpected::Died,
        other => return Err(not_ported(format!("the saga status {other}"))),
    };
    Ok(story.saga(saga, &key, status))
}
