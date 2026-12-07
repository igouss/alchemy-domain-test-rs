//! The model's pure callbacks, called by the runtime as it decides and folds.
//!
//! A callback that throws (or answers with something it may not) is a
//! [`Fault`] whose payload is the error the run rejects with (`CALLBACK` or
//! `INVALID`): the runtime halts the run, and nothing it did after counts.
//! A throw that upstream takes as a defect (a projection's, an archive's, a
//! query's) is one here too: an `Err` the story reports.

mod aggregates;
mod decisions;
mod keys;
mod policies;
mod projections;
mod queries;
mod revisions;
mod views;

pub use aggregates::{decide, evolve, invariant, reply, target};
pub use decisions::{Answered, Deciding, decide_across, decision_reply};
pub use keys::Keyed;
pub use policies::{policy_keys, reacting};
pub use projections::{
    Projecting, Revised, Written, project, project_rewrite, projection_keys, rewrite_of,
};
pub use queries::{ask, page_of, take};
pub use revisions::{archive, rewrite_event, rollup};
pub use views::{Folding, view_emit, view_fold, view_keys};

use crate::def::ModelDef;
use crate::js::{self, callback_error};
use crate::value::JsVal;
use alchemy_domain_test::aggregate::Envelope;
use alchemy_domain_test::dynamic::{Fault, Origin, ServiceKey, StreamRef};
use js_sys::{Object, Reflect};
use std::any::Any;
use wasm_bindgen::JsValue;

/// A callback's error, as the fault that halts the run.
fn threw(what: &str, error: &JsValue) -> Fault {
    js::fault(callback_error(what, error))
}

/// A value a callback answered, kept; `what` names the callback, for an error.
fn snapshot(value: &JsValue, what: impl FnOnce() -> String) -> Result<JsVal, Fault> {
    JsVal::from_js(value).map_err(|error| {
        threw(
            &format!("{} answered with a value that is not JSON data", what()),
            &error,
        )
    })
}

/// The services provided to what is running, by key, in the order the
/// model's stories and handlers first named them.
fn services<'a>(def: &ModelDef, service: impl Fn(&ServiceKey) -> Option<&'a dyn Any>) -> JsValue {
    let found = Object::new();
    for key in def.services().iter() {
        let value = service(&ServiceKey::Named(key.clone()))
            .and_then(|value| value.downcast_ref::<JsVal>());
        if let Some(value) = value {
            let _ = Reflect::set(&found, &key.as_str().into(), &value.to_js());
        }
    }
    found.into()
}

/// Where an event comes from, as a handler sees it: `{aggregate, id}` or `{view, id}`.
pub fn source_of(source: &StreamRef) -> JsValue {
    let kind = match source.origin() {
        Origin::Aggregate(_) => "aggregate",
        Origin::View(_) => "view",
    };
    js::object(&[
        (kind, source.origin().name().as_str().into()),
        ("id", source.key().into()),
    ])
}

/// An event's envelope as upstream's: `{id, stream, seq, at, commandId, correlationId}`.
///
/// # Errors
/// `INVALID`, as the fault: a `seq` or `at` past a JS number's integers.
pub fn envelope_of(envelope: &Envelope<'_>) -> Result<JsValue, Fault> {
    Ok(js::envelope(
        envelope.id,
        envelope.stream,
        &js::int(envelope.seq).map_err(js::fault)?,
        &js::int(envelope.at().millis()).map_err(js::fault)?,
        envelope.command_id,
        envelope.correlation_id,
    ))
}
