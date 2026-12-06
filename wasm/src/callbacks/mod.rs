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

pub use aggregates::{decide, evolve, invariant, reply};
pub use decisions::{Answered, Deciding, decide_across, decision_reply};
pub use keys::Keyed;
pub use policies::{policy_keys, reacting};
pub use projections::{
    Projecting, Revised, Written, project, project_rewrite, projection_keys, rewrite_of,
};
pub use queries::{ask, page_of, take};
pub use revisions::{archive, rewrite_event, rollup};
pub use views::{Folding, view_emit, view_fold, view_keys};

use crate::def::{ModelDef, SourceDef};
use crate::js::{self, callback_error};
use crate::value::JsVal;
use alchemy_domain_test::aggregate::Envelope;
use alchemy_domain_test::dynamic::{Fault, ServiceKey, StreamRef};
use alchemy_domain_test::time::Timestamp;
use js_sys::{Object, Reflect};
use std::any::Any;
use wasm_bindgen::JsValue;

/// A callback's error, as the fault that halts the run.
fn threw(what: &str, error: &JsValue) -> Fault {
    js::fault(callback_error(what, error))
}

fn snapshot(value: &JsValue, what: &str) -> Result<JsVal, Fault> {
    JsVal::from_js(value).map_err(|error| {
        threw(
            &format!("{what} answered with a value that is not JSON data"),
            &error,
        )
    })
}

/// The services provided to what is running, by key, in the order the
/// model's stories and handlers first named them.
fn services<'a>(def: &ModelDef, service: impl Fn(&ServiceKey) -> Option<&'a dyn Any>) -> JsValue {
    let found = Object::new();
    for key in def.services() {
        let value = service(&ServiceKey::Named(key.clone()))
            .and_then(|value| value.downcast_ref::<JsVal>());
        if let Some(value) = value {
            let _ = Reflect::set(&found, &key.as_str().into(), &value.to_js());
        }
    }
    found.into()
}

/// Where an event comes from, as a handler sees it: `{aggregate, id}` or `{view, id}`.
pub fn source_of(def: &ModelDef, source: SourceDef, id: &str) -> JsValue {
    let kind = match source {
        SourceDef::Aggregate(_) => "aggregate",
        SourceDef::View(_) => "view",
    };
    js::object(&[
        (kind, def.source_name(source).as_str().into()),
        ("id", id.into()),
    ])
}

/// An event's envelope as upstream's: `{id, stream, seq, at, commandId, correlationId}`.
fn envelope_of(envelope: &Envelope<'_>) -> JsValue {
    js::object(&[
        ("id", envelope.id.into()),
        ("stream", envelope.stream.into()),
        ("seq", js::uint(envelope.seq)),
        ("at", js::int(envelope.at().millis())),
        ("commandId", envelope.command_id.into()),
        ("correlationId", envelope.correlation_id.into()),
    ])
}

/// The envelope of an event delivered from `source` (an instance, or a view
/// key that emitted it), as `envelope_of` has it.
pub fn delivered_envelope(
    source: &StreamRef,
    seq: u64,
    at: Timestamp,
    command_id: &str,
    correlation_id: &str,
) -> JsValue {
    let stream = source.to_string();
    envelope_of(&Envelope::new(
        source.key(),
        &stream,
        seq,
        at,
        command_id,
        correlation_id,
    ))
}
