//! The Rust model on a definition: one spec of the library's dynamic layer
//! per block of the definition, whose closures call its JavaScript
//! callbacks (see `callbacks` and `task`). Blocks are declared in the
//! order the definition's kinds are read, so the model's definition
//! problems come in that order.

mod aggregates;
mod decisions;
mod policies;
mod projections;
mod queries;
mod revisions;
mod sagas;
mod views;

use aggregates::aggregate;
use decisions::decision;
use policies::policy;
use projections::projection;
use queries::query;
use revisions::{compaction, rewrite};
use sagas::saga;
use views::view;

use crate::callbacks::{self, Keyed};
use crate::def::{ModelDef, SourceDef};
use crate::value::{JsVal, js_of};
use alchemy_domain_test::dynamic::{DeliveryVal, Fault, ModelSpec, OperationSpec, StreamSpec, Val};
use std::rc::Rc;

/// The model a definition describes.
pub fn model(def: &Rc<ModelDef>) -> ModelSpec {
    let mut spec = ModelSpec::new(def.name.clone());
    for at in 0..def.aggregates.len() {
        spec = spec.aggregate(aggregate(def, at));
    }
    for at in 0..def.views.len() {
        if let Some(view) = view(def, at) {
            spec = spec.view(view);
        }
    }
    for at in 0..def.policies.len() {
        spec = spec.policy(policy(def, at));
    }
    for at in 0..def.projections.len() {
        spec = spec.projection(projection(def, at));
    }
    for stream in &def.streams {
        spec = spec.stream(StreamSpec::new(stream.name.clone()));
    }
    for at in 0..def.decisions.len() {
        spec = spec.decision(decision(def, at));
    }
    for at in 0..def.queries.len() {
        spec = spec.query(query(def, at));
    }
    for at in 0..def.sagas.len() {
        spec = spec.saga(saga(def, at));
    }
    for at in 0..def.rewrites.len() {
        spec = spec.rewrite(rewrite(def, at));
    }
    for at in 0..def.compactions.len() {
        spec = spec.compaction(compaction(def, at));
    }
    for operation in &def.operations {
        spec = spec.operation(OperationSpec::new(
            operation.system.clone(),
            operation.name.clone(),
        ));
    }
    spec
}

/// The state of a source after an event, as a handler is given it: a
/// view's, or none for an aggregate (whose deliveries carry no state).
/// What a `keyOf` is given for an event delivered from `source`.
fn keyed<'a>(source: SourceDef, delivered: &DeliveryVal<'a>) -> Result<Keyed<'a>, Fault> {
    Ok(Keyed {
        source,
        id: delivered.source.key(),
        event: js_of(delivered.event, "an event")?,
        state: source_state(source, delivered.state)?,
        envelope: callbacks::delivered_envelope(
            delivered.source,
            delivered.seq,
            delivered.at,
            delivered.command_id,
            delivered.correlation_id,
        ),
    })
}

fn source_state(source: SourceDef, state: &Val) -> Result<Option<&JsVal>, Fault> {
    match source {
        SourceDef::Aggregate(_) => Ok(None),
        SourceDef::View(_) => js_of(state, "a view's state").map(Some),
    }
}
