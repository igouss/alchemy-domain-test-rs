//! A projection's typed lowering: the [`ProjectionSpec`] a [`Projection`]
//! is held as, the [`ProjectionSources`] it lists its sources and streams
//! in, and the handler each run builds.

use crate::aggregate::Ref;
use crate::definition::{Consumer, DefinitionProblem};
use crate::dynamic::{
    DeliveryVal, Fault, InputVal, Name, ProjectionHandler, ProjectionSourceSpec, ProjectionSpec,
    RewrittenVal, StreamSpec, Val,
};
use crate::message::{Defect, typed};
use crate::resources::Resources;
use crate::view::Source;
use crate::view::lower::parts;
use std::any::TypeId;
use std::rc::Rc;

use super::{Input, Projection, Projects, Rewrites, Rewritten, Stream, StreamWrites, stream_spec};

/// How a projection of type `P` handles the inputs of one of its sources,
/// and follows the source's rewrites if it does.
struct ProjectOn<P> {
    project: ProjectFn<P>,
    rewrite: Option<RewriteFn<P>>,
}

/// How a projection of type `P` handles one input of a source.
type ProjectFn<P> = fn(&P, &InputVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

/// How a projection of type `P` follows one rewritten input of a source.
type RewriteFn<P> = fn(&P, &RewrittenVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

/// A projection as one run holds it: its instance (and the store it owns),
/// and how it handles each source it lists.
struct BoundProjection<P> {
    projection: P,
    on: Rc<[ProjectOn<P>]>,
}

impl<P: Projection> ProjectionHandler for BoundProjection<P> {
    fn project(
        &self,
        source: usize,
        input: &InputVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        Ok((self.on[source].project)(&self.projection, input, writes))
    }

    fn follows(&self, source: usize) -> bool {
        self.on[source].rewrite.is_some()
    }

    fn rewrite(
        &self,
        source: usize,
        input: &RewrittenVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        let rewrite = self.on[source].rewrite.ok_or_else(|| {
            Fault::new(format!(
                "{} was handed a rewrite of a source it does not follow",
                P::NAME
            ))
        })?;
        Ok(rewrite(&self.projection, input, writes))
    }
}

/// Hand a projection one input of `S`.
fn project_on<P: Projects<S>, S: Source>(
    projection: &P,
    input: &InputVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let (event, state) =
        parts::<S>(input.event, input.state).map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Input {
        key: input.key,
        route: input.route,
        source: &source,
        event,
        state,
        envelope: input.envelope.clone(),
        position: input.position,
    };
    projection.project(&input, writes)
}

/// Hand a projection's `rewrite` handler one input of `S` a rewrite changed.
fn rewrite_on<P: Rewrites<S>, S: Source>(
    projection: &P,
    input: &RewrittenVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let taken = || -> Result<_, Fault> {
        Ok((
            input
                .before
                .map(|event| typed::<S::Event>(event, "an event"))
                .transpose()?,
            input
                .after
                .map(|event| typed::<S::Event>(event, "an event"))
                .transpose()?,
            input
                .state
                .map(|state| typed::<S::State>(state, "a source's state"))
                .transpose()?,
        ))
    };
    let (before, after, state) = taken().map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Rewritten {
        key: input.key,
        route: input.route,
        source: &source,
        envelope: input.envelope.clone(),
        before,
        after,
        state,
        position: input.position,
    };
    projection.rewrite(&input, writes)
}

/// The sources a projection consumes and the streams it writes, as its
/// [`Projection::sources`] lists them.
pub struct ProjectionSources<P: Projection> {
    name: Name,
    sources: Vec<ProjectionSourceSpec>,
    on: Vec<ProjectOn<P>>,
    writes: Vec<StreamSpec>,
    problems: Vec<DefinitionProblem>,
}

impl<P: Projection> ProjectionSources<P> {
    /// A source it consumes: an aggregate, or a view's emitted events.
    pub fn from<S: Source>(&mut self) -> &mut Self
    where
        P: Projects<S>,
    {
        let origin = S::origin();
        if self.sources.iter().any(|other| other.origin == origin) {
            self.problems.push(DefinitionProblem::SourceTwice {
                consumer: Consumer::Projection(self.name.clone()),
                origin,
            });
            return self;
        }
        let spec = ProjectionSourceSpec::new(origin)
            .consumes(|event: &Val| Ok(<P as Projects<S>>::consumes(typed(event, "an event")?)))
            .keys(|delivered: &DeliveryVal<'_>| {
                let (event, state) = parts::<S>(delivered.event, delivered.state)?;
                let source = Ref::new(delivered.source.key());
                Ok(<P as Projects<S>>::keys(&source, event, state))
            });
        self.sources.push(ProjectionSourceSpec {
            ty: Some(S::block_type()),
            ..spec
        });
        self.on.push(ProjectOn {
            project: project_on::<P, S>,
            rewrite: None,
        });
        self
    }

    /// A source it consumes whose rewrites it follows (upstream's `rewrite`
    /// handler): list it with `from` first. A projection given events a
    /// rewrite changes needs this, or the rewrite fails the story.
    pub fn rewrites<S: Source>(&mut self) -> &mut Self
    where
        P: Rewrites<S>,
    {
        let origin = S::origin();
        let Some(at) = self.sources.iter().position(|s| s.origin == origin) else {
            self.problems.push(DefinitionProblem::FollowsUnconsumed {
                projection: self.name.clone(),
                origin,
            });
            return self;
        };
        self.on[at].rewrite = Some(rewrite_on::<P, S>);
        self
    }

    /// A stream it writes. Each stream has exactly one writer.
    pub fn writes<St: Stream>(&mut self) -> &mut Self {
        let stream = stream_spec::<St>();
        if !self.writes.contains(&stream) {
            self.writes.push(stream);
        }
        self
    }
}

/// A projection each run builds afresh with `make`, lowered: its spec, and
/// the problems in the list of its sources.
pub(crate) fn projection_spec<P: Projection>(
    make: impl Fn(&mut Resources) -> P + 'static,
) -> (ProjectionSpec, Vec<DefinitionProblem>) {
    let name = Name::of_static(P::NAME);
    let mut sources = ProjectionSources {
        name: name.clone(),
        sources: Vec::new(),
        on: Vec::new(),
        writes: Vec::new(),
        problems: Vec::new(),
    };
    P::sources(&mut sources);
    let on: Rc<[ProjectOn<P>]> = sources.on.into();
    let projection = ProjectionSpec {
        ty: Some(TypeId::of::<P>()),
        sources: sources.sources,
        writes: sources.writes,
        ..ProjectionSpec::new(name, move |resources| {
            let handler: Rc<dyn ProjectionHandler> = Rc::new(BoundProjection {
                projection: make(resources),
                on: on.clone(),
            });
            Ok(handler)
        })
    };
    (projection, sources.problems)
}
