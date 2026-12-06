//! A projection's spec, and its handler in one run.

use super::{keyed, source_state};
use crate::callbacks::{self, Projecting, Revised, Written};
use crate::def::ModelDef;
use crate::run_handle::RunHandle;
use crate::value::js_of;
use alchemy_domain_test::dynamic::{
    DeliveryVal, Fault, InputVal, ProjectionHandler, ProjectionSourceSpec, ProjectionSpec,
    RewrittenVal, StreamSpec, Val,
};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::model::Resources;
use alchemy_domain_test::projection::StreamWrites;
use js_sys::Function;
use std::rc::Rc;

pub(super) fn projection(def: &Rc<ModelDef>, p: usize) -> ProjectionSpec {
    let projection = &def.projections[p];
    let build = {
        let def = def.clone();
        move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            let rewrite = callbacks::rewrite_of(&def, p, &run)?;
            Ok(Rc::new(JsProjection {
                def: def.clone(),
                index: p,
                run,
                rewrite,
            }) as Rc<dyn ProjectionHandler>)
        }
    };
    let mut spec = ProjectionSpec::new(projection.name.clone(), build);
    for &source in &projection.from {
        let keys = {
            let def = def.clone();
            move |delivered: &DeliveryVal<'_>| {
                callbacks::projection_keys(&def, p, &keyed(source, delivered)?)
            }
        };
        let mut spec_of = ProjectionSourceSpec::new(def.origin(source)).keys(keys);
        if let Some(on) = &projection.on {
            spec_of = spec_of.on(on.clone());
        }
        spec = spec.source(spec_of);
    }
    for &stream in &projection.writes {
        spec = spec.writes(StreamSpec::new(def.streams[stream].name.clone()));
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

impl JsProjection {
    fn stream(&self, at: usize) -> StreamSpec {
        StreamSpec::new(self.def.streams[at].name.clone())
    }

    /// What a handler wrote, for the runtime to apply in order.
    fn write(&self, written: Vec<Written>, writes: &mut StreamWrites) {
        for write in written {
            match write {
                Written::Append(stream, event) => {
                    writes.append_to(&self.stream(stream), Val::new(event));
                }
                Written::Replace(stream, events) => {
                    writes.replace_in(
                        &self.stream(stream),
                        events.into_iter().map(Val::new).collect(),
                    );
                }
            }
        }
    }
}

impl ProjectionHandler for JsProjection {
    fn project(
        &self,
        source: usize,
        input: &InputVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        let source = self.def.projections[self.index].from[source];
        let projecting = Projecting {
            source,
            id: input.source.key(),
            key: input.key,
            route: input.route,
            event: js_of(input.event, "an event")?,
            state: source_state(source, input.state)?,
            envelope: &input.envelope,
            position: input.position,
        };
        Ok(
            callbacks::project(&self.def, self.index, &self.run, &projecting)?
                .map(|written| self.write(written, writes)),
        )
    }

    fn follows(&self, _: usize) -> bool {
        self.rewrite.is_some()
    }

    fn rewrite(
        &self,
        source: usize,
        input: &RewrittenVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        let rewrite = self.rewrite.as_ref().ok_or_else(|| {
            Fault::new(format!(
                "{} was handed a rewrite, and this run does not follow rewrites",
                self.def.projections[self.index].name
            ))
        })?;
        self.follow(rewrite, source, input, writes)
    }
}

impl JsProjection {
    /// Hand its `rewrite` handler one input a rewrite changed.
    fn follow(
        &self,
        rewrite: &Function,
        source: usize,
        input: &RewrittenVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        let source = self.def.projections[self.index].from[source];
        let revised = Revised {
            source,
            id: input.source.key(),
            key: input.key,
            route: input.route,
            before: input
                .before
                .map(|event| js_of(event, "an event"))
                .transpose()?,
            after: input
                .after
                .map(|event| js_of(event, "an event"))
                .transpose()?,
            state: match input.state {
                Some(state) => source_state(source, state)?,
                None => None,
            },
            envelope: &input.envelope,
            position: input.position,
        };
        Ok(
            callbacks::project_rewrite(&self.def, self.index, rewrite, &self.run, &revised)?
                .map(|written| self.write(written, writes)),
        )
    }
}
