//! Steps about sagas: `Start`, `Signal` and `Saga`.

use super::{text, value};
use crate::def::ModelDef;
use crate::js::{self, get, has, not_ported};
use alchemy_domain_test::dynamic::{DynScenario, Name, Val};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::saga::{SagaExpected, SagaStatus};
use wasm_bindgen::JsValue;

/// The saga run a step names: `saga` and `key`.
fn saga_run(def: &ModelDef, step: &JsValue) -> Result<(Name, String), JsValue> {
    let saga = def.saga(&text(step, "saga")?)?.name.clone();
    Ok((saga, js::key(&get(step, "key"), "key")?))
}

/// A `Start` step: a saga run started under a key.
pub(super) fn start(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let (saga, key) = saga_run(def, step)?;
    let input = value(step, "input")?;
    Ok(sc.start(saga, &key, Val::new(input)))
}

/// A `Signal` step: a signal sent to a saga run.
pub(super) fn signal(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let (saga, key) = saga_run(def, step)?;
    let signal = text(step, "signal")?;
    let given = value(step, "value")?;
    Ok(sc.signal(saga, &key, signal, Val::new(given)))
}

/// A `Saga` step: a saga run's status.
pub(super) fn saga(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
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
    Ok(sc.saga(saga, &key, status))
}
