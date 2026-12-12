//! One run's handlers: what each of the model's factories built for it, over
//! the run's one [`Resources`]. Each run (each order a story explores, each
//! sequence `Verify` runs) has its own, so nothing one run writes reaches
//! another (upstream builds a story's Layer per order, Story.ts).

use crate::definition::{DefinitionError, DefinitionProblem};
use crate::dynamic::{
    BuiltQuery, CompactionHandler, EntryVal, Fault, PolicyHandler, ProjectionHandler, ReadGuard,
    SagaHandler, Val, Validate,
};
use crate::host::BuildError;
use crate::model::ModelDef;
use crate::resources::Resources;
use std::rc::Rc;

/// The handlers of one run, each at its definition's place in the model.
pub(crate) struct Handlers {
    /// What the handlers share, for a story to read with its `resource` step.
    pub resources: Resources,
    pub policies: Vec<PolicyHandler>,
    pub projections: Vec<Rc<dyn ProjectionHandler>>,
    pub queries: Vec<BuiltQuery>,
    /// Each view's validator, if it has one.
    pub view_validators: Vec<Option<Validate<Val>>>,
    /// Each stream's validator, if it has one.
    pub stream_validators: Vec<Option<Validate<EntryVal>>>,
    pub sagas: Vec<SagaHandler>,
    pub compactions: Vec<Rc<dyn CompactionHandler>>,
    /// Each compaction's `after_events`, as its handler said once built.
    pub compact_after: Vec<Option<u64>>,
}

impl Handlers {
    /// Build every handler of the model, over one fresh `Resources`.
    ///
    /// # Errors
    /// The first fault of a factory, or every projection a rewrite reaches
    /// whose handler does not follow it.
    pub fn build(model: &ModelDef) -> Result<Handlers, BuildError> {
        let mut resources = Resources::default();
        let projections: Vec<Rc<dyn ProjectionHandler>> = model
            .projections
            .iter()
            .map(|def| (def.build)(&mut resources))
            .collect::<Result<_, _>>()?;
        if let Err(refused) = unfollowed(model, &projections) {
            // What the factories built is let go, as at a run's end.
            resources.release()?;
            return Err(refused);
        }
        let queries =
            model.queries.iter().map(|def| def.build(&mut resources)).collect::<Result<_, _>>()?;
        let view_validators = (model.views.iter())
            .map(|view| validator(&view.guard, &mut resources))
            .collect::<Result<_, _>>()?;
        let stream_validators = (model.streams.iter())
            .map(|stream| validator(&stream.guard, &mut resources))
            .collect::<Result<_, _>>()?;
        let compactions: Vec<Rc<dyn CompactionHandler>> = model
            .compactions
            .iter()
            .map(|def| (def.build)(&mut resources))
            .collect::<Result<_, _>>()?;
        let policies = model
            .policies
            .iter()
            .map(|def| (def.build)(&mut resources))
            .collect::<Result<_, _>>()?;
        let sagas =
            model.sagas.iter().map(|def| (def.build)(&mut resources)).collect::<Result<_, _>>()?;
        let compact_after = compactions
            .iter()
            .map(|handler: &Rc<dyn CompactionHandler>| handler.after_events())
            .collect();
        Ok(Handlers {
            resources,
            policies,
            projections,
            queries,
            view_validators,
            stream_validators,
            sagas,
            compactions,
            compact_after,
        })
    }
}

/// The validator a view's or a stream's guard builds, if it has one.
fn validator<S>(
    guard: &ReadGuard<S>,
    resources: &mut Resources,
) -> Result<Option<Validate<S>>, Fault> {
    guard.validator.as_ref().map(|build| build(resources)).transpose()
}

/// Whether the model's handlers, as one run builds them, refuse it: built,
/// checked and let go again.
///
/// # Errors
/// The refusal, or the fault of a factory or of a release.
pub(crate) fn refusal(model: &ModelDef) -> Result<(), BuildError> {
    Handlers::build(model)?.resources.release()?;
    Ok(())
}

/// Every projection a rewrite of the model reaches through a source its
/// handler does not follow (upstream's `MissingRewriteHandler`, Model.ts), once
/// per rewrite, as a refusal of the model.
fn unfollowed(
    model: &ModelDef,
    projections: &[Rc<dyn ProjectionHandler>],
) -> Result<(), BuildError> {
    let mut problems = Vec::new();
    for (r, rewrite) in model.rewrites.iter().enumerate() {
        for (p, s) in model.reach(r) {
            let problem = DefinitionProblem::MissingRewriteHandler {
                projection: model.projections[p].name.clone(),
                rewrite: rewrite.listing.name.clone(),
            };
            if projections[p].rewriter(s).is_none() && !problems.contains(&problem) {
                problems.push(problem);
            }
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(BuildError::Refused(DefinitionError { model: model.name.clone(), problems }))
}
