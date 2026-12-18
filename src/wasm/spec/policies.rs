use super::keyed;
use crate::dynamic::{PolicyHandler, PolicySourceSpec, PolicySpec, TriggerVal, Val};
use crate::model::Resources;
use crate::wasm::callbacks;
use crate::wasm::def::ModelDef;
use crate::wasm::run_handle::RunHandle;
use crate::wasm::task;
use crate::wasm::value::js_of;
use std::rc::Rc;

pub(super) fn policy(def: &Rc<ModelDef>, p: usize) -> PolicySpec {
    let policy = &def.policies[p];
    let build = {
        let def = def.clone();
        move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            let def = def.clone();
            let handler: PolicyHandler = Rc::new(move |_, cx, trigger| {
                Box::pin(task::react(def.clone(), p, run.clone(), cx, trigger))
            });
            Ok(handler)
        }
    };
    let mut spec = PolicySpec::new(policy.name.clone(), build);
    for source in &policy.from {
        let reacting = {
            let def = def.clone();
            move |event: &Val| callbacks::reacting(&def, p, js_of(event, "an event")?)
        };
        let keys = {
            let def = def.clone();
            move |trigger: &TriggerVal| {
                let policy = &def.policies[p];
                callbacks::routed_keys(
                    &policy.name,
                    policy.key_of.as_ref(),
                    &keyed(&trigger.delivered())?,
                )
            }
        };
        let mut source = PolicySourceSpec::new(source.clone()).reacts(reacting).keys(keys);
        if let Some(on) = &policy.on {
            source = source.on(on.clone());
        }
        spec = spec.source(source);
    }
    spec
}
