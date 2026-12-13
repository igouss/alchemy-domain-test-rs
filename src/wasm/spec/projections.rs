use super::{keyed, source_state};
use crate::Defect;
use crate::dynamic::{
    DeliveryVal, Fault, Handed, Handled, InputVal, ProjectionHandler, ProjectionSourceSpec,
    ProjectionSpec, RewrittenVal, StreamSpec, Val, each,
};
use crate::model::Resources;
use crate::stream::StreamWrites;
use crate::wasm::callbacks::{self, Projecting, Revised, Written};
use crate::wasm::def::ModelDef;
use crate::wasm::run_handle::RunHandle;
use crate::wasm::value::js_of;
use js_sys::Function;
use std::rc::Rc;

pub(super) fn projection(def: &Rc<ModelDef>, p: usize) -> ProjectionSpec {
    let projection = &def.projections[p];
    let build = {
        let def = def.clone();
        move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            let rewrite = callbacks::rewrite_of(&def, p, &run)?;
            Ok(Rc::new(JsProjection { def: def.clone(), index: p, run, rewrite })
                as Rc<dyn ProjectionHandler>)
        }
    };
    let mut spec = ProjectionSpec::new(projection.name.clone(), build);
    for source in &projection.from {
        let keys = {
            let def = def.clone();
            move |delivered: &DeliveryVal<'_>| {
                callbacks::projection_keys(&def, p, &keyed(delivered)?)
            }
        };
        let mut spec_of = ProjectionSourceSpec::new(source.clone()).keys(keys);
        if let Some(on) = &projection.on {
            spec_of = spec_of.on(on.clone());
        }
        spec = spec.source(spec_of);
    }
    for stream in &projection.writes {
        spec = spec.writes(StreamSpec::new(stream.clone()));
    }
    spec
}

/// One run's projection: its callbacks, with what `build` made for the run.
struct JsProjection {
    def: Rc<ModelDef>,
    index: usize,
    run: Rc<RunHandle>,
    /// Its `rewrite` handler, when this run follows rewrites (of any of its
    /// sources, as upstream's `rewrite` handler does).
    rewrite: Option<Function>,
}

/// What a handler wrote, for the runtime to apply in order.
fn write(written: Vec<Written>, writes: &mut StreamWrites) {
    for write in written {
        match write {
            Written::Append(stream, event) => {
                writes.append_to(&StreamSpec::new(stream), Val::new(event));
            }
            Written::Replace(stream, events) => {
                writes.replace_in(
                    &StreamSpec::new(stream),
                    events.into_iter().map(Val::new).collect(),
                );
            }
        }
    }
}

/// Each input of a run is handed to JavaScript on its own, as `[input]`.
impl ProjectionHandler for JsProjection {
    fn batch(&self) -> usize {
        1
    }

    fn follows(&self, _: usize) -> bool {
        self.rewrite.is_some()
    }

    fn project(&self, run: &mut [Handed<InputVal<'_>>]) -> Handled {
        each(run, |handed| self.project_one(&handed.input, &mut handed.writes))
    }

    fn rewrite(&self, run: &mut [Handed<RewrittenVal<'_>>]) -> Handled {
        let Some(rewrite) = &self.rewrite else {
            return Ok(Ok(()));
        };
        each(run, |handed| self.follow(rewrite, &handed.input, &mut handed.writes))
    }
}

impl JsProjection {
    fn project_one(
        &self,
        input: &InputVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        let projecting = Projecting {
            source: input.source,
            key: input.key,
            route: input.route,
            event: js_of(input.event, "an event")?,
            state: source_state(input.source, input.state)?,
            envelope: &input.envelope,
            position: input.position,
        };
        Ok(callbacks::project(&self.def, self.index, &self.run, &projecting)?
            .map(|written| write(written, writes)))
    }

    fn follow(
        &self,
        rewrite: &Function,
        input: &RewrittenVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        let revised = Revised {
            source: input.source,
            key: input.key,
            route: input.route,
            before: input.before.map(|event| js_of(event, "an event")).transpose()?,
            after: input.after.map(|event| js_of(event, "an event")).transpose()?,
            state: match input.state {
                Some(state) => source_state(input.source, state)?,
                None => None,
            },
            envelope: &input.envelope,
            position: input.position,
        };
        Ok(callbacks::project_rewrite(&self.def, self.index, rewrite, &self.run, &revised)?
            .map(|written| write(written, writes)))
    }
}
