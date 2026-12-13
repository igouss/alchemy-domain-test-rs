//! A projection lowered for the runtime: its sources, and the handler each
//! run builds, which hands each input to the typed handler of its source.

use super::{Projection, Projects, Rewrites, Rewritten, sealed};
use crate::Defect;
use crate::Fold;
use crate::aggregate::Ref;
use crate::block::Name;
use crate::block::list::tuples;
use crate::definition::DefinitionProblem;
use crate::dynamic::{
    DeliveryVal, Fault, Handed, Handled, InputVal, ProjectionHandler, ProjectionSourceSpec,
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

type ProjectFn<P> = fn(&P, &InputVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

pub(super) type RewriteFn<P> = fn(&P, &RewrittenVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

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

    fn project(&self, run: &mut [Handed<InputVal<'_>>]) -> Handled {
        let projected = each(run, |handed| {
            let project = self.on[handed.source].project;
            Ok(project(&self.projection, &handed.input, &mut handed.writes))
        })?;
        Ok(projected.and_then(|()| self.flush()))
    }

    fn rewrite(&self, run: &mut [Handed<RewrittenVal<'_>>]) -> Handled {
        let followed = each(run, |handed| {
            let rewrite = self.on[handed.source].rewrite;
            Ok(rewrite.map_or(Ok(()), |rewrite| {
                rewrite(&self.projection, &handed.input, &mut handed.writes)
            }))
        })?;
        Ok(followed.and_then(|()| self.flush()))
    }
}

impl<P: Projection> BoundProjection<P> {
    fn flush(&self) -> Result<(), Stopped> {
        <P::Batches as sealed::Batching<P>>::flush(&self.projection)
            .map_err(|defect| Stopped { input: None, defect })
    }
}

fn project_on<P: Projects<S>, S: Source>(
    projection: &P,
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
    projection: &P,
    input: &RewrittenVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let taken = || -> Result<_, Fault> {
        Ok((
            input.before.map(|event| typed::<S::Event>(event, "an event")).transpose()?,
            input.after.map(|event| typed::<S::Event>(event, "an event")).transpose()?,
            input.state.map(|state| typed::<S::State>(state, "a source's state")).transpose()?,
        ))
    };
    let (before, after, state) = taken().map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Rewritten {
        key: input.key,
        route: input.route,
        source: &source,
        envelope: input.envelope,
        before,
        after,
        state,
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
                let (sources, on) = [$(projected::<P, $s>()),*].into_iter().unzip();
                sealed::Projected { sources, on }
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
    let sealed::Projected { sources, mut on } = <P::Sources as sealed::ProjectedBy<P>>::projected();
    let mut problems = Vec::new();
    if batch == 0 {
        problems.push(DefinitionProblem::EmptyBatch { projection: Name::of_static(P::NAME) });
    }
    for (origin, rewrite) in <P::Rewrites as sealed::FollowedBy<P>>::followed().0 {
        match sources.iter().position(|source| source.origin == origin) {
            Some(at) => on[at].rewrite = Some(rewrite),
            None => problems.push(DefinitionProblem::FollowsUnconsumed {
                projection: Name::of_static(P::NAME),
                origin,
            }),
        }
    }
    let on: Rc<[ProjectOn<P>]> = on.into();
    let projection = ProjectionSpec {
        ty: Some(TypeId::of::<P>()),
        sources,
        writes: <P::Writes as sealed::Streams>::streams(),
        ..ProjectionSpec::new(Name::of_static(P::NAME), move |resources| {
            let handler: Rc<dyn ProjectionHandler> =
                Rc::new(BoundProjection { projection: make(resources), on: on.clone(), batch });
            Ok(handler)
        })
    };
    (projection, problems)
}
