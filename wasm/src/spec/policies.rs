//! A policy's spec: its sources, and the task its handler runs as.

use super::keyed;
use crate::callbacks;
use crate::def::ModelDef;
use crate::run_handle::RunHandle;
use crate::task;
use crate::value::js_of;
use alchemy_domain_test::dynamic::{PolicyHandler, PolicySourceSpec, PolicySpec, TriggerVal, Val};
use alchemy_domain_test::model::Resources;
use std::rc::Rc;

pub(super) fn policy(def: &Rc<ModelDef>, p: usize) -> PolicySpec {
    let policy = &def.policies[p];
    let build = {
        let def = def.clone();
        move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            let def = def.clone();
            let handler: PolicyHandler = Rc::new(move |source, cx, trigger| {
                let source = def.policies[p].from[source];
                Box::pin(task::react(
                    def.clone(),
                    p,
                    run.clone(),
                    cx,
                    source,
                    trigger,
                ))
            });
            Ok(handler)
        }
    };
    let mut spec = PolicySpec::new(policy.name.clone(), build);
    for &source in &policy.from {
        let reacting = {
            let def = def.clone();
            move |event: &Val| callbacks::reacting(&def, p, js_of(event, "an event")?)
        };
        let keys = {
            let def = def.clone();
            move |trigger: &TriggerVal| {
                callbacks::policy_keys(&def, p, &keyed(source, &trigger.delivered())?)
            }
        };
        let mut source = PolicySourceSpec::new(def.origin(source))
            .reacts(reacting)
            .keys(keys);
        if let Some(on) = &policy.on {
            source = source.on(on.clone());
        }
        spec = spec.source(source);
    }
    spec
}
