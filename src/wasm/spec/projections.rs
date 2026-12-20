use super::{keyed, source_state};
use crate::Defect;
use crate::dynamic::{
    DeliveryVal, Fault, Handed, Handled, InputVal, ProjectionHandler, ProjectionSourceSpec,
    ProjectionSpec, RewrittenVal, Stopped, StreamSpec, Val,
};
use crate::model::Resources;
use crate::projection::RewriteChange;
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
            let batch = callbacks::batch_of(&def, p, &run)?;
            Ok(Box::new(JsProjection { def: def.clone(), index: p, run, rewrite, batch })
                as Box<dyn ProjectionHandler>)
        }
    };
    let mut spec = ProjectionSpec::new(projection.name.clone(), build);
    for source in &projection.from {
        let keys = {
            let def = def.clone();
            move |delivered: &DeliveryVal<'_>| {
                let projection = &def.projections[p];
                callbacks::routed_keys(
                    &projection.name,
                    projection.key_of.as_ref(),
                    &keyed(delivered)?,
                )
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
    batch: usize,
}

/// Each input's writes, for the runtime to apply in order; or the call's
/// defect, which stops a run of one input at it, and a longer run at its end.
fn ended<I>(
    run: &mut [Handed<I>],
    answered: Result<Vec<Vec<Written>>, Defect>,
) -> Result<(), Stopped> {
    let written =
        answered.map_err(|defect| Stopped { input: (run.len() == 1).then_some(0), defect })?;
    for (handed, written) in run.iter_mut().zip(written) {
        for write in written {
            match write {
                Written::Append(stream, event) => {
                    handed.writes.append_to(&StreamSpec::new(stream), Val::new(event));
                }
                Written::Replace(stream, events) => {
                    handed.writes.replace_in(
                        &StreamSpec::new(stream),
                        events.into_iter().map(Val::new).collect(),
                    );
                }
            }
        }
    }
    Ok(())
}

/// Each run is handed to JavaScript in one call, as an array of its inputs.
impl ProjectionHandler for JsProjection {
    fn batch(&self) -> usize {
        self.batch
    }

    fn follows(&self, _: usize) -> bool {
        self.rewrite.is_some()
    }

    fn project(&mut self, run: &mut [Handed<InputVal<'_>>]) -> Handled {
        let inputs =
            run.iter().map(|handed| projecting(&handed.input)).collect::<Result<Vec<_>, _>>()?;
        let answered = callbacks::project(&self.def, self.index, &self.run, &inputs)?;
        Ok(ended(run, answered))
    }

    fn rewrite(&mut self, run: &mut [Handed<RewrittenVal<'_>>]) -> Handled {
        let Some(rewrite) = &self.rewrite else {
            return Ok(Ok(()));
        };
        let inputs =
            run.iter().map(|handed| revised(&handed.input)).collect::<Result<Vec<_>, _>>()?;
        let answered =
            callbacks::project_rewrite(&self.def, self.index, rewrite, &self.run, &inputs)?;
        Ok(ended(run, answered))
    }
}

fn projecting<'a>(input: &'a InputVal<'_>) -> Result<Projecting<'a>, Fault> {
    Ok(Projecting {
        source: input.source,
        key: input.key,
        route: input.route,
        event: js_of(input.event, "an event")?,
        state: source_state(input.source, input.state)?,
        envelope: &input.envelope,
        position: input.position,
    })
}

fn revised<'a>(input: &'a RewrittenVal<'_>) -> Result<Revised<'a>, Fault> {
    let (before, after, state) = match input.change {
        RewriteChange::Added { event, state } => {
            (None, Some(js_of(event, "an event")?), source_state(input.source, state)?)
        }
        RewriteChange::Replaced { before, after, state } => (
            Some(js_of(before, "an event")?),
            Some(js_of(after, "an event")?),
            source_state(input.source, state)?,
        ),
        RewriteChange::Removed { before } => (Some(js_of(before, "an event")?), None, None),
    };
    Ok(Revised {
        source: input.source,
        key: input.key,
        route: input.route,
        before,
        after,
        state,
        envelope: &input.envelope,
        position: input.position,
    })
}
