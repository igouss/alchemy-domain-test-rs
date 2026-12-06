//! Policies and sagas written in JavaScript, run as the runtime's tasks.
//!
//! A JavaScript handler is given an `Fx`. Each effect it asks for (send a
//! command, call an operation, read a state, sleep, ...) returns a promise and
//! queues a request; the Rust task performs the requests one at a time,
//! through the library's `DynEffects`, inside its own poll, and settles the
//! promises. While the handler is between requests (its promise chain has not
//! run yet), the task tells the runtime it is still in the middle of its turn
//! (`DynEffects::hold`): nothing else runs until it asks for its next effect
//! or ends. So a task's turns end where a Rust task's would, at its effects, and
//! how long JavaScript takes to get there cannot change the orders explored.

mod calls;
mod commands;
mod fx;
mod revisions;
mod sagas;
mod turn;

pub use calls::adapt;
pub use fx::Fx;

use crate::callbacks::{delivered_envelope, source_of};
use crate::def::{ModelDef, SourceDef};
use crate::js::{self, get};
use crate::run_handle::RunHandle;
use crate::sealed;
use crate::shapes::{self, js, ok, settled};
use crate::telemetry;
use crate::value::{JsVal, js_of};
use alchemy_domain_test::aggregate::Refused;
use alchemy_domain_test::dynamic::{DynEffects, Name, RunCause, StreamRef, TriggerVal, Val};
use alchemy_domain_test::effects::Effects;
use commands::{providing, schedule};
use fx::Effect;
use js_sys::Array;
use revisions::revise;
use sagas::saga_effect;
use std::rc::Rc;
use std::time::Duration;
use turn::run_task;
use wasm_bindgen::prelude::*;

async fn perform(def: &ModelDef, cx: &Effects, effect: Effect) -> Result<JsValue, JsValue> {
    Ok(match effect {
        Effect::Send {
            command,
            services,
            command_id,
        } => {
            let command = Val::new(def.command(&command)?);
            let cx = providing(def, cx, services);
            match command_id {
                None => shapes::receipt(cx.send_val(command).await)?,
                Some(command_id) => match cx.send_val_as(&command_id, command).await {
                    Ok(receipt) => shapes::receipt(Ok(receipt))?,
                    Err(Refused::Rejected(rejection)) => shapes::receipt(Err(rejection))?,
                    Err(Refused::CommandIdReused(reused)) => shapes::failed(shapes::reused(reused)),
                },
            }
        }
        Effect::Call {
            system,
            operation,
            args,
        } => {
            let at = def.operation(&system, &operation)?;
            let operation = def.operations[at].reference();
            settled(
                cx.call_op(&operation, Val::new(args))
                    .await
                    .map_err(js::interrupted)?,
            )?
        }
        Effect::Scheduling(effect) => schedule(def, cx, effect).await?,
        Effect::State { aggregate, id } => {
            let at = def.aggregate(&aggregate)?;
            let stream = StreamRef::aggregate(def.aggregates[at].name.clone(), id);
            let state = cx
                .state_of(&stream)
                .ok_or_else(|| def.missing("aggregate", &aggregate))?;
            js(&state)?
        }
        Effect::View { view, key } => {
            let at = def.view(&view)?;
            match cx.view_of(&def.views[at].name, &key) {
                Some(state) => js(&state)?,
                None => JsValue::UNDEFINED,
            }
        }
        Effect::Saga(effect) => saga_effect(def, cx, effect).await?,
        Effect::Revision(effect) => revise(def, cx, effect).await?,
        Effect::Sleep(ms) => {
            (cx.sleep_for(Duration::from_millis(ms)).await).map_err(js::interrupted)?;
            JsValue::UNDEFINED
        }
        Effect::Wait { signal, timeout } => {
            let signal = Name::from(signal);
            match timeout {
                None => js(&cx.wait_signal(&signal).await.map_err(js::interrupted)?)?,
                Some(ms) => {
                    let waited = cx.wait_signal_for(&signal, Duration::from_millis(ms)).await;
                    match waited.map_err(js::interrupted)? {
                        Some(value) => ok(js(&value)?),
                        None => js::object(&[("ok", false.into())]),
                    }
                }
            }
        }
        Effect::Interrupted => cx.interrupted().await,
        Effect::Now => js::int(cx.now().millis()),
        Effect::Shred(subject) => {
            cx.shred(&subject).await;
            JsValue::UNDEFINED
        }
        Effect::Open(value) => sealed::open(|sealed| cx.open(sealed), &value.to_js())?,
        Effect::Seal { subject, value } => {
            sealed::write(&cx.seal(subject, value.json().to_string()), value.json())
        }
        Effect::Settle(value) => cx.settle(value).to_js(),
    })
}

/// A policy's reaction to one event of its source `source`.
pub async fn react(
    def: Rc<ModelDef>,
    index: usize,
    run: Rc<RunHandle>,
    cx: Effects,
    source: SourceDef,
    trigger: TriggerVal,
) {
    let event = match js_of(&trigger.event, "an event") {
        Ok(event) => event.to_js(),
        Err(fault) => return cx.defect(fault.to_string()).await,
    };
    let state = match source {
        SourceDef::Aggregate(_) => JsValue::NULL,
        SourceDef::View(_) => match js_of(&trigger.state, "a view's state") {
            Ok(state) => state.to_js(),
            Err(fault) => return cx.defect(fault.to_string()).await,
        },
    };
    // `{aggregate, id}` or `{view, id}`, with the rest of the trigger.
    let trigger_js = source_of(&def, source, trigger.source.key());
    for (key, value) in [
        ("key", JsValue::from(trigger.key.as_str())),
        (
            "route",
            trigger
                .route
                .as_deref()
                .map_or(JsValue::UNDEFINED, JsValue::from),
        ),
        ("event", event),
        ("state", state),
        (
            "envelope",
            delivered_envelope(
                &trigger.source,
                trigger.seq,
                trigger.at,
                &trigger.command_id,
                &trigger.correlation_id,
            ),
        ),
    ] {
        let _ = js_sys::Reflect::set(&trigger_js, &key.into(), &value);
    }
    let react = def.policies[index].react.clone();
    run_task(&def, &cx, |fx| {
        react.call3(&JsValue::UNDEFINED, &trigger_js, &fx, run.value())
    })
    .await;
}

/// `{ok: true, value}` or `{ok: false, error}`, as a result.
pub fn result_of(value: &JsValue) -> Result<Result<JsVal, JsVal>, String> {
    match get(value, "ok").as_bool() {
        Some(true) => JsVal::from_js(&get(value, "value")).map(Ok),
        Some(false) => JsVal::from_js(&get(value, "error")).map(Err),
        None => {
            return Err(format!(
                "{} is not {{ok: true, value}} or {{ok: false, error}}",
                js::describe(value)
            ));
        }
    }
    .map_err(|error| js::describe(&error))
}

/// A saga run.
/// What started a saga run, as upstream's `RunCause` (Saga.ts):
/// `{correlationId, trace?}`, `trace` the span it was started in.
fn cause_js(cause: Option<RunCause>) -> JsValue {
    let Some(cause) = cause else {
        return JsValue::UNDEFINED;
    };
    let mut fields = vec![("correlationId", JsValue::from(cause.correlation_id))];
    if let Some(trace) = &cause.trace {
        fields.push(("trace", telemetry::context_js(Some(trace))));
    }
    js::object(&fields)
}

pub async fn saga(
    def: Rc<ModelDef>,
    index: usize,
    run: Rc<RunHandle>,
    cx: Effects,
    key: String,
    input: Val,
) -> Result<Val, Val> {
    let input = match js_of(&input, "a saga's input") {
        Ok(input) => input.to_js(),
        Err(fault) => return cx.defect(fault.to_string()).await,
    };
    let saga = &def.sagas[index];
    let key = JsValue::from(key);
    let cause = cause_js(cx.run_cause());
    let ended = run_task(&def, &cx, |fx| {
        saga.run.apply(
            &JsValue::UNDEFINED,
            &Array::of5(&key, &input, &fx, run.value(), &cause),
        )
    })
    .await;
    match result_of(&ended) {
        Ok(result) => result.map(Val::new).map_err(Val::new),
        Err(problem) => {
            let defect = format!("the saga {} ended with {problem}", saga.name);
            cx.defect(defect).await
        }
    }
}
