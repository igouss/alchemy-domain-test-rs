//! Commands a handler sends or schedules, with the services it provides.

use super::fx::Scheduling;
use crate::def::ModelDef;
use crate::js;
use crate::shapes::{self, Provided};
use alchemy_domain_test::dynamic::{DynEffects, ServiceKey, StreamRef, Val};
use alchemy_domain_test::effects::Effects;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// The policy's or saga's effects, with the services given with one command.
pub(super) fn providing(def: &ModelDef, cx: &Effects, services: Provided) -> Effects {
    let mut cx = cx.clone();
    for (key, value) in services {
        cx = cx.with_service(ServiceKey::Named(def.service(&key)), Rc::new(value));
    }
    cx
}

/// `fx.schedule` and `fx.unschedule`.
pub(super) async fn schedule(
    def: &ModelDef,
    cx: &Effects,
    effect: Scheduling,
) -> Result<JsValue, JsValue> {
    Ok(match effect {
        Scheduling::Schedule {
            command,
            services,
            due,
        } => {
            let command = def.command(&command)?;
            let cx = providing(def, cx, services);
            // A decision's command cannot be scheduled: the runtime dies.
            let receipt = cx.schedule_val(Val::new(command), due).await;
            js::object(&[
                ("commandId", receipt.command_id.into()),
                ("at", js::int(receipt.at.millis())),
            ])
        }
        Scheduling::Unschedule {
            aggregate,
            id,
            command_id,
        } => {
            let at = def.aggregate(&aggregate)?;
            let name = &def.aggregates[at].name;
            let stream = StreamRef::aggregate(name.clone(), id.clone());
            shapes::unscheduled(cx.unschedule_on(&stream, &command_id))
        }
    })
}
