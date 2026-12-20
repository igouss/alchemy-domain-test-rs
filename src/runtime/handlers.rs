//! One run's handlers: what each of the model's factories built for it, over
//! the run's one [`Resources`]. Each run (each order a story explores, each
//! sequence `Verify` runs) has its own, so nothing one run writes reaches
//! another (upstream builds a story's Layer per order, Story.ts).

use crate::definition::{DefinitionError, DefinitionProblem};
use crate::dynamic::{
    BuiltQuery, CompactionHandler, EntryVal, Fault, PolicyHandler, ProjectionHandler, SagaHandler,
    Val, Validate, ValidatedRead,
};
use crate::model::ModelDef;
use crate::resources::Resources;
use std::cell::RefCell;
use std::rc::Rc;

use super::Unbuilt;

/// A built compaction handler paired with its `after_events` threshold.
pub(crate) struct BuiltCompaction {
    pub handler: Rc<dyn CompactionHandler>,
    pub after_events: Option<u64>,
}

/// The handlers of one run, each at its definition's place in the model.
pub(crate) struct Handlers {
    /// What the handlers share, for a story to read with its `resource`
    /// step, and a projection built afresh to take again.
    pub resources: RefCell<Resources>,
    pub policies: Vec<PolicyHandler>,
    pub queries: Vec<BuiltQuery>,
    pub view_validators: Vec<Option<Validate<Val>>>,
    pub stream_validators: Vec<Option<Validate<EntryVal>>>,
    pub sagas: Vec<SagaHandler>,
    pub compactions: Vec<BuiltCompaction>,
}

impl Handlers {
    /// Fails at the first fault of a factory, or with every projection a rewrite reaches whose
    /// handler does not follow it.
    pub(crate) fn build(
        model: &ModelDef,
    ) -> Result<(Handlers, Vec<Box<dyn ProjectionHandler>>), Unbuilt> {
        let mut resources = Resources::default();
        let projections: Vec<Box<dyn ProjectionHandler>> = model
            .projections
            .iter()
            .map(|def| (def.build)(&mut resources))
            .collect::<Result<_, _>>()?;
        if let Err(refused) = unfollowed(model, &projections) {
            resources.release()?;
            return Err(refused);
        }
        let queries =
            model.queries.iter().map(|def| def.build(&mut resources)).collect::<Result<_, _>>()?;
        let view_validators = (model.views.iter())
            .map(|view| validator(view.guard.as_ref(), &mut resources))
            .collect::<Result<_, _>>()?;
        let stream_validators = (model.streams.iter())
            .map(|stream| validator(stream.guard.as_ref(), &mut resources))
            .collect::<Result<_, _>>()?;
        let compactions: Vec<BuiltCompaction> = model
            .compactions
            .iter()
            .map(|def| {
                let handler = (def.build)(&mut resources)?;
                let after_events = handler.after_events();
                Ok(BuiltCompaction { handler, after_events })
            })
            .collect::<Result<_, Fault>>()?;
        let policies = model
            .policies
            .iter()
            .map(|def| (def.build)(&mut resources))
            .collect::<Result<_, _>>()?;
        let sagas =
            model.sagas.iter().map(|def| (def.build)(&mut resources)).collect::<Result<_, _>>()?;
        Ok((
            Handlers {
                resources: RefCell::new(resources),
                policies,
                queries,
                view_validators,
                stream_validators,
                sagas,
                compactions,
            },
            projections,
        ))
    }
}

fn validator<S>(
    guard: Option<&ValidatedRead<S>>,
    resources: &mut Resources,
) -> Result<Option<Validate<S>>, Fault> {
    guard.map(|guard| (guard.build)(resources)).transpose()
}

/// Whether the model's handlers, as one run builds them, refuse it: built,
/// checked and let go again.
pub(crate) fn refusal(model: &ModelDef) -> Result<(), Unbuilt> {
    let (handlers, _) = Handlers::build(model)?;
    handlers.resources.borrow_mut().release()?;
    Ok(())
}

/// Every projection a rewrite of the model reaches through a source its
/// handler does not follow (upstream's `MissingRewriteHandler`, Model.ts), once
/// per rewrite, as a refusal of the model.
fn unfollowed(model: &ModelDef, projections: &[Box<dyn ProjectionHandler>]) -> Result<(), Unbuilt> {
    let mut problems = Vec::new();
    for (r, rewrite) in model.rewrites.iter().enumerate() {
        for (p, s) in model.reach(r) {
            let problem = DefinitionProblem::MissingRewriteHandler {
                projection: model.projections[p].name.clone(),
                rewrite: rewrite.name().clone(),
            };
            if !projections[p].follows(s) && !problems.contains(&problem) {
                problems.push(problem);
            }
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(Unbuilt::Refused(DefinitionError { model: model.name.clone(), problems }))
}
