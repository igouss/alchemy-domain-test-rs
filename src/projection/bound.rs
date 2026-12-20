//! A projection lowered for the runtime: its sources, and the handler each
//! run builds, which hands each input to the typed handler of its source.

use super::{Projection, Projects, RewriteChange, Rewrites, Rewritten, sealed};
use crate::Defect;
use crate::Fold;
use crate::aggregate::Ref;
use crate::block::Name;
use crate::block::list::tuples;
use crate::definition::DefinitionProblem;
use crate::dynamic::{
    DeliveryVal, Handed, Handled, InputVal, ProjectionHandler, ProjectionSourceSpec,
    ProjectionSpec, RewrittenVal, Stopped, StreamSpec, each,
};
use crate::message::typed;
use crate::resources::Resources;
use crate::stream::{Stream, StreamWrites, stream_spec};
use crate::view::{Source, parts};
use std::any::TypeId;
use std::rc::Rc;

pub(super) struct ProjectOn<P> {
    project: ProjectFn<P>,
    rewrite: Option<RewriteFn<P>>,
}

type ProjectFn<P> = fn(&mut P, &InputVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

pub(super) type RewriteFn<P> =
    fn(&mut P, &RewrittenVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

struct BoundProjection<P> {
    projection: P,
    on: Rc<[ProjectOn<P>]>,
    batch: usize,
}

impl<P: Projection> ProjectionHandler for BoundProjection<P> {
    fn batch(&self) -> usize {
        self.batch
    }

    fn follows(&self, source: usize) -> bool {
        self.on[source].rewrite.is_some()
    }

    fn project(&mut self, run: &mut [Handed<InputVal<'_>>]) -> Handled {
        let on = &self.on;
        let projection = &mut self.projection;
        let projected = each(run, |handed| {
            let project = on[handed.source].project;
            Ok(project(projection, &handed.input, &mut handed.writes))
        })?;
        Ok(projected.and_then(|()| self.flush()))
    }

    fn rewrite(&mut self, run: &mut [Handed<RewrittenVal<'_>>]) -> Handled {
        let on = &self.on;
        let projection = &mut self.projection;
        let followed = each(run, |handed| {
            let rewrite = on[handed.source].rewrite;
            Ok(rewrite
                .map_or(Ok(()), |rewrite| rewrite(projection, &handed.input, &mut handed.writes)))
        })?;
        Ok(followed.and_then(|()| self.flush()))
    }
}

impl<P: Projection> BoundProjection<P> {
    fn flush(&mut self) -> Result<(), Stopped> {
        <P::Batches as sealed::Batching<P>>::flush(&mut self.projection)
            .map_err(|defect| Stopped { input: None, defect })
    }
}

fn project_on<P: Projects<S>, S: Source>(
    projection: &mut P,
    input: &InputVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let (event, state) =
        parts::<S>(input.event, input.state).map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Fold {
        key: input.key,
        route: input.route,
        source: &source,
        event,
        state,
        envelope: input.envelope,
        position: input.position,
    };
    projection.project(&input, writes)
}

fn rewrite_on<P: Rewrites<S>, S: Source>(
    projection: &mut P,
    input: &RewrittenVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let change = match input.change {
        RewriteChange::Added { event, state } => {
            let (event, state) =
                parts::<S>(event, state).map_err(|fault| Defect::new(fault.to_string()))?;
            RewriteChange::Added { event, state }
        }
        RewriteChange::Replaced { before, after, state } => {
            let before = typed::<S::Event>(before, "an event")
                .map_err(|fault| Defect::new(fault.to_string()))?;
            let (after, state) =
                parts::<S>(after, state).map_err(|fault| Defect::new(fault.to_string()))?;
            RewriteChange::Replaced { before, after, state }
        }
        RewriteChange::Removed { before } => {
            let before = typed::<S::Event>(before, "an event")
                .map_err(|fault| Defect::new(fault.to_string()))?;
            RewriteChange::Removed { before }
        }
    };
    let source = Ref::new(input.source.key());
    let input = Rewritten {
        key: input.key,
        route: input.route,
        source: &source,
        envelope: input.envelope,
        change,
        position: input.position,
    };
    projection.rewrite(&input, writes)
}

fn projected<P: Projects<S>, S: Source>() -> (ProjectionSourceSpec, ProjectOn<P>) {
    let mut spec = ProjectionSourceSpec::new(S::origin()).keys(|delivered: &DeliveryVal<'_>| {
        let (event, state) = parts::<S>(delivered.event, delivered.state)?;
        let source = Ref::new(delivered.source.key());
        Ok(<P as Projects<S>>::keys(&source, event, state))
    });
    if let Some(tags) = <P as Projects<S>>::ON.tags() {
        spec = spec.on(tags);
    }
    let spec = ProjectionSourceSpec { ty: Some(S::block_type()), ..spec };
    (spec, ProjectOn { project: project_on::<P, S>, rewrite: None })
}

macro_rules! projected_by {
    ($($s:ident)*) => {
        impl<P: $(Projects<$s> +)*, $($s: Source),*> sealed::ProjectedBy<P> for ($($s,)*) {
            fn projected() -> sealed::Projected<P> {
                sealed::Projected(vec![$(projected::<P, $s>()),*])
            }
        }
    };
}

macro_rules! followed_by {
    ($($s:ident)*) => {
        impl<P: $(Rewrites<$s> +)*, $($s: Source),*> sealed::FollowedBy<P> for ($($s,)*) {
            fn followed() -> sealed::Followed<P> {
                sealed::Followed(vec![$(($s::origin(), rewrite_on::<P, $s> as RewriteFn<P>)),*])
            }
        }
    };
}

/// The streams a projection writes, each once: each stream has exactly one writer.
macro_rules! streams {
    ($($s:ident)*) => {
        impl<$($s: Stream),*> sealed::Streams for ($($s,)*) {
            fn streams() -> Vec<StreamSpec> {
                let mut written: Vec<StreamSpec> = Vec::new();
                for stream in [$(stream_spec::<$s>()),*] {
                    if !written.contains(&stream) {
                        written.push(stream);
                    }
                }
                written
            }
        }
    };
}

tuples!(projected_by);
tuples!(followed_by);
tuples!(streams);

/// The projection `P`, which each run builds with `make`, handed `batch`
/// rows of a key's input log at most at once.
pub(crate) fn projection_spec<P: Projection>(
    batch: usize,
    make: impl Fn(&mut Resources) -> P + 'static,
) -> (ProjectionSpec, Vec<DefinitionProblem>) {
    let mut projected = <P::Sources as sealed::ProjectedBy<P>>::projected().0;
    let mut problems = Vec::new();
    if batch == 0 {
        problems.push(DefinitionProblem::EmptyBatch { projection: Name::of_static(P::NAME) });
    }
    for (origin, rewrite) in <P::Rewrites as sealed::FollowedBy<P>>::followed().0 {
        match projected.iter_mut().find(|(source, _)| source.origin == origin) {
            Some((_, on)) => on.rewrite = Some(rewrite),
            None => problems.push(DefinitionProblem::FollowsUnconsumed {
                projection: Name::of_static(P::NAME),
                origin,
            }),
        }
    }
    let (sources, on): (Vec<_>, Vec<_>) = projected.into_iter().unzip();
    let on: Rc<[ProjectOn<P>]> = on.into();
    let projection = ProjectionSpec {
        ty: Some(TypeId::of::<P>()),
        sources,
        writes: <P::Writes as sealed::Streams>::streams(),
        ..ProjectionSpec::new(Name::of_static(P::NAME), move |resources| {
            let handler: Box<dyn ProjectionHandler> =
                Box::new(BoundProjection { projection: make(resources), on: on.clone(), batch });
            Ok(handler)
        })
    };
    (projection, problems)
}
