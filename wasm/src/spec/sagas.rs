//! A saga's spec: the task each run is.

use crate::def::ModelDef;
use crate::run_handle::RunHandle;
use crate::task;
use alchemy_domain_test::dynamic::{SagaHandler, SagaSpec};
use alchemy_domain_test::model::Resources;
use std::rc::Rc;

pub(super) fn saga(def: &Rc<ModelDef>, s: usize) -> SagaSpec {
    let build = {
        let def = def.clone();
        move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            let def = def.clone();
            let handler: SagaHandler = Rc::new(move |cx, key, input| {
                Box::pin(task::saga(def.clone(), s, run.clone(), cx, key, input))
            });
            Ok(handler)
        }
    };
    let spec = SagaSpec::new(def.sagas[s].name.clone(), build);
    if def.sagas[s].observes_runs {
        spec.observes_runs()
    } else {
        spec
    }
}
