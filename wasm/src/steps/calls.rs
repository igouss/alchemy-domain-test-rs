//! Steps about calls to external operations: `Call`, `Answer` and `Returned`.

use super::{predicate, text, value};
use crate::def::ModelDef;
use crate::js::{self, get, has, invalid};
use crate::value::{JsVal, Thrown};
use alchemy_domain_test::dynamic::{DynStory, Val};
use wasm_bindgen::JsValue;

/// A `Call` step: a call to an external operation.
pub(super) fn call(def: &ModelDef, story: DynStory, step: &JsValue) -> Result<DynStory, JsValue> {
    let at = def.operation(&text(step, "system")?, &text(step, "operation")?)?;
    let operation = def.operations[at].reference();
    let call_tag = js::optional_string(&get(step, "tag"), "tag")?;
    let accepts: Box<dyn Fn(&Val) -> bool> = if has(step, "check") {
        Box::new(predicate(js::function(&get(step, "check"), "check")?))
    } else if has(step, "args") {
        let args = value(step, "args")?;
        Box::new(move |actual: &Val| {
            actual
                .downcast_ref::<JsVal>()
                .is_some_and(|actual| js::partial_match(args.json(), actual.json()))
        })
    } else {
        Box::new(|_: &Val| true)
    };
    Ok(match &call_tag {
        Some(call_tag) => story.call_as(call_tag, &operation, accepts),
        None => story.call(&operation, accepts),
    })
}

/// An `Answer` step: how a stubbed call ends.
pub(super) fn answer(def: &ModelDef, story: DynStory, step: &JsValue) -> Result<DynStory, JsValue> {
    let at = def.operation(&text(step, "system")?, &text(step, "operation")?)?;
    let operation = def.operations[at].reference();
    let call_tag = js::optional_string(&get(step, "tag"), "tag")?;
    let exit = get(step, "exit");
    let kind = js::string(&get(&exit, "_tag"), "exit._tag")?;
    let exit_value = |key: &str| value(&exit, key).map(Val::new);
    Ok(match (kind.as_str(), call_tag.as_deref()) {
        ("Success", None) => story.succeed(&operation, exit_value("value")?),
        ("Success", Some(named)) => story.succeed_as(named, &operation, exit_value("value")?),
        ("Failure", None) => story.fail(&operation, exit_value("error")?),
        ("Failure", Some(named)) => story.fail_as(named, &operation, exit_value("error")?),
        ("Die", None) => story.die(&operation, Thrown::defect(get(&exit, "defect"))),
        ("Die", Some(named)) => {
            story.die_as(named, &operation, Thrown::defect(get(&exit, "defect")))
        }
        (other, _) => {
            return Err(invalid(format!("exit._tag is Success, Failure or Die, not {other}")));
        }
    })
}

/// A `Returned` step: how a call the story did not stub ended.
pub(super) fn returned(
    def: &ModelDef,
    story: DynStory,
    step: &JsValue,
) -> Result<DynStory, JsValue> {
    let at = def.operation(&text(step, "system")?, &text(step, "operation")?)?;
    let operation = def.operations[at].reference();
    let call_tag = js::optional_string(&get(step, "tag"), "tag")?;
    let expected = get(step, "expected");
    let kind = js::string(&get(&expected, "_tag"), "expected._tag")?;
    let expected_value = |key: &str| value(&expected, key).map(Val::new);
    Ok(match (kind.as_str(), call_tag.as_deref()) {
        ("Success", None) => story.returned(&operation, expected_value("value")?),
        ("Success", Some(named)) => story.returned_as(named, &operation, expected_value("value")?),
        ("Failure", None) => story.failed(&operation, expected_value("error")?),
        ("Failure", Some(named)) => story.failed_as(named, &operation, expected_value("error")?),
        ("Died", None) => story.died(&operation),
        ("Died", Some(named)) => story.died_as(named, &operation),
        (other, _) => {
            return Err(invalid(format!("expected._tag is Success, Failure or Died, not {other}")));
        }
    })
}
