//! Steps about commands: `Given` history, `When` and `Then`.

use super::{instance, value};
use crate::def::ModelDef;
use crate::js::{self, get, invalid};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::{DynScenario, Val};
use alchemy_domain_test::story::Expected;
use wasm_bindgen::JsValue;

fn expected(item: &JsValue) -> Result<Expected<Val>, JsValue> {
    let order = get(item, "~order");
    if order.is_undefined() {
        return JsVal::from_js(item).map(|event| Expected::Event(Val::new(event)));
    }
    let items = js::list(&get(item, "items"), "a group's items")?
        .iter()
        .map(expected)
        .collect::<Result<Vec<_>, _>>()?;
    match order.as_string().as_deref() {
        Some("any") => Ok(Expected::AnyOrder(items)),
        Some("in") => Ok(Expected::InOrder(items)),
        _ => Err(invalid(format!(
            "a group's ~order is \"any\" or \"in\", not {}",
            js::describe(&order)
        ))),
    }
}

/// A `Given` step: events already recorded on an instance.
pub(super) fn given(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let stream = instance(def, step)?;
    let events = js::list(&get(step, "events"), "events")?
        .iter()
        .map(|event| JsVal::from_js(event).map(Val::new))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sc.given(&stream, events))
}

/// A `When` step: a command sent, under its `commandId` when the step names one.
pub(super) fn when(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let command = Val::new(def.command(&value(step, "command")?)?);
    Ok(
        match js::optional_string(&get(step, "commandId"), "When's commandId")? {
            Some(command_id) => sc.when_as(&command_id, command),
            None => sc.when(command),
        },
    )
}

/// A `Then` step: the events the last command recorded on an instance.
pub(super) fn then(
    def: &ModelDef,
    sc: DynScenario,
    step: &JsValue,
) -> Result<DynScenario, JsValue> {
    let stream = instance(def, step)?;
    let events = js::list(&get(step, "events"), "events")?
        .iter()
        .map(expected)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(if events.is_empty() {
        sc.then_nothing(&stream)
    } else {
        sc.then(&stream, events)
    })
}
