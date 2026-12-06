//! One run's handlers: what each of the model's factories built for it, over
//! the run's one [`Resources`]. Each run (each order a story explores, each
//! sequence `Verify` runs) has its own, so nothing one run writes reaches
//! another (upstream builds a story's Layer per order, Story.ts).

use crate::definition::{DefinitionError, DefinitionProblem};
use crate::dynamic::{
    BuiltQuery, CompactionHandler, Fault, PolicyHandler, ProjectionHandler, SagaHandler,
};
use crate::model::ModelDef;
use crate::resources::Resources;
use std::fmt;
use std::rc::Rc;

/// Why a run's handlers could not be built.
#[derive(Clone, Debug)]
pub(crate) enum Unbuilt {
    /// A factory's fault.
    Faulted(Fault),
    /// What they were built as refuses the model: a projection a rewrite
    /// reaches does not follow its rewrites (upstream refuses the Layer so).
    Refused(DefinitionError),
}

impl From<Fault> for Unbuilt {
    fn from(fault: Fault) -> Unbuilt {
        Unbuilt::Faulted(fault)
    }
}

/// As a host's build and a halted story say it.
impl fmt::Display for Unbuilt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unbuilt::Faulted(fault) => write!(f, "a host callback failed: {fault}"),
            Unbuilt::Refused(error) => error.fmt(f),
        }
    }
}

/// The handlers of one run, each at its definition's place in the model.
pub(crate) struct Handlers {
    /// What the handlers share, for a story to read with its `resource` step.
    pub resources: Resources,
    pub policies: Vec<PolicyHandler>,
    pub projections: Vec<Rc<dyn ProjectionHandler>>,
    pub queries: Vec<BuiltQuery>,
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
    pub fn build(model: &ModelDef) -> Result<Handlers, Unbuilt> {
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
        let queries = model
            .queries
            .iter()
            .map(|def| def.build(&mut resources))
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
        let sagas = model
            .sagas
            .iter()
            .map(|def| (def.build)(&mut resources))
            .collect::<Result<_, _>>()?;
        let compact_after = compactions
            .iter()
            .map(|handler: &Rc<dyn CompactionHandler>| handler.after_events())
            .collect();
        Ok(Handlers {
            resources,
            policies,
            projections,
            queries,
            sagas,
            compactions,
            compact_after,
        })
    }
}

/// Whether the model's handlers, as one run builds them, refuse it: built,
/// checked and let go again.
///
/// # Errors
/// The refusal, or the fault of a factory or of a release.
pub(crate) fn refusal(model: &ModelDef) -> Result<(), Unbuilt> {
    Handlers::build(model)?.resources.release()?;
    Ok(())
}

/// Every projection a rewrite of the model reaches through a source its
/// handler does not follow (upstream's `MissingRewriteHandler`, Model.ts), once
/// per rewrite, as a refusal of the model.
fn unfollowed(model: &ModelDef, projections: &[Rc<dyn ProjectionHandler>]) -> Result<(), Unbuilt> {
    let mut problems = Vec::new();
    for (r, rewrite) in model.rewrites.iter().enumerate() {
        for (p, s) in model.reach(r) {
            let problem = DefinitionProblem::MissingRewriteHandler {
                projection: model.projections[p].name.clone(),
                rewrite: rewrite.name.clone(),
            };
            if !projections[p].follows(s) && !problems.contains(&problem) {
                problems.push(problem);
            }
        }
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(Unbuilt::Refused(DefinitionError {
        model: model.name.clone(),
        problems,
    }))
}
