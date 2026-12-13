//! Policies and sagas written in JavaScript, run as the runtime's tasks.
//!
//! A JavaScript handler is given an `Fx`. Each effect it asks for (send a
//! command, call an operation, read a state, sleep, ...) returns a promise and
//! queues a request; the Rust task performs the requests one at a time,
//! through the library's `Effects` by name, inside its own poll, and settles the
//! promises. While the handler is between requests (its promise chain has not
//! run yet), the task tells the runtime it is still in the middle of its turn
//! (`Effects::hold`): nothing else runs until it asks for its next effect
//! or ends. So a task's turns end where a Rust task's would, at its effects, and
//! how long JavaScript takes to get there cannot change the orders explored.

mod calls;
mod commands;
mod fx;
mod revisions;
mod sagas;
mod turn;

pub(crate) use calls::adapt;
pub use fx::Fx;

use crate::Effects;
use crate::aggregate::Refused;
use crate::block::{Name, Origin};
use crate::dynamic::{TriggerVal, Val};
use crate::telemetry::SpanContext;
use crate::wasm::callbacks::{envelope_of, source_of};
use crate::wasm::def::ModelDef;
use crate::wasm::js::{self, get};
use crate::wasm::run_handle::RunHandle;
use crate::wasm::sealed;
use crate::wasm::shapes::{self, js, ok, settled};
use crate::wasm::telemetry;
use crate::wasm::value::{JsVal, js_of};
use commands::{providing, schedule};
use fx::Effect;
use js_sys::Array;
use revisions::revise;
use sagas::saga_effect;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;
use turn::run_task;
use wasm_bindgen::prelude::*;

async fn perform(def: &ModelDef, cx: &Effects, effect: Effect) -> Result<JsValue, JsValue> {
    Ok(match effect {
        Effect::Send { command, services, command_id } => {
            let command = Val::new(command);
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
        Effect::Call { system, operation, args } => {
            let at = def.operation(&system, &operation)?;
            let operation = def.operations[at].reference();
            settled(cx.call_op(&operation, Val::new(args)).await.map_err(js::interrupted)?)?
        }
        Effect::Scheduling(effect) => schedule(def, cx, effect).await?,
        Effect::State { aggregate, id } => {
            let stream = def.instance(&aggregate, id)?;
            js(&cx.state_of(&stream).await)?
        }
        Effect::View { view, key } => match cx.view_of(&def.view(&view)?.name, &key).await {
            Some(state) => js(&state)?,
            None => JsValue::UNDEFINED,
        },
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
        Effect::Now => js::int(cx.now().millis())?,
        Effect::Shred(subject) => {
            cx.shred(&subject).await;
            JsValue::UNDEFINED
        }
        Effect::Open(value) => sealed::open(|sealed| cx.open(sealed), &value.to_js())?,
        Effect::Seal { subject, value } => {
            sealed::write(&Effects::seal(subject, value.json().to_string()), value.json())
        }
        Effect::Settle(value) => Effects::settle(value).to_js(),
    })
}

/// A policy's reaction to one event of one of its sources.
pub(crate) async fn react(
    def: Rc<ModelDef>,
    index: usize,
    run: Rc<RunHandle>,
    cx: Effects,
    trigger: TriggerVal,
) {
    let event = match js_of(&trigger.event, "an event") {
        Ok(event) => event.to_js(),
        Err(fault) => return cx.defect(fault.to_string()).await,
    };
    let state = match trigger.source.origin() {
        Origin::Aggregate(_) => JsValue::NULL,
        Origin::View(_) => match js_of(&trigger.state, "a view's state") {
            Ok(state) => state.to_js(),
            Err(fault) => return cx.defect(fault.to_string()).await,
        },
    };
    let envelope = match envelope_of(&trigger.envelope.envelope()) {
        Ok(envelope) => envelope,
        Err(fault) => return cx.defect(fault.to_string()).await,
    };
    let trigger_js = source_of(&trigger.source);
    for (key, value) in [
        ("key", JsValue::from(trigger.key.as_str())),
        ("route", trigger.route.as_deref().map_or(JsValue::UNDEFINED, JsValue::from)),
        ("event", event),
        ("state", state),
        ("envelope", envelope),
    ] {
        let _ = js_sys::Reflect::set(&trigger_js, &key.into(), &value);
    }
    let react = def.policies[index].react.clone();
    run_task(&def, &cx, |fx| react.call3(&JsValue::UNDEFINED, &trigger_js, &fx, run.value())).await;
}

/// `{ok: true, value}` or `{ok: false, error}`, as a result.
pub(crate) fn result_of(value: &JsValue) -> Result<Result<JsVal, JsVal>, NotAResult> {
    match get(value, "ok").as_bool() {
        Some(true) => JsVal::from_js(&get(value, "value")).map(Ok),
        Some(false) => JsVal::from_js(&get(value, "error")).map(Err),
        None => return Err(NotAResult::Shape(value.clone())),
    }
    .map_err(NotAResult::Value)
}

/// Why a JavaScript value is not a result: it is not `{ok, value}` or `{ok, error}`, or what
/// it holds is no value the binding takes (the error that says why).
pub(crate) enum NotAResult {
    Shape(JsValue),
    Value(JsValue),
}

impl fmt::Display for NotAResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotAResult::Shape(value) => {
                write!(
                    f,
                    "{} is not {{ok: true, value}} or {{ok: false, error}}",
                    js::describe(value)
                )
            }
            NotAResult::Value(error) => f.write_str(&js::describe(error)),
        }
    }
}

/// What started a saga run, as upstream's `RunCause` (Saga.ts):
/// `{correlationId, trace?}`, `trace` the span it was started in.
fn cause_js(cause: Option<(&str, Option<&SpanContext>)>) -> JsValue {
    let Some((correlation_id, trace)) = cause else {
        return JsValue::UNDEFINED;
    };
    let mut fields = vec![("correlationId", JsValue::from(correlation_id))];
    if let Some(trace) = trace {
        fields.push(("trace", telemetry::context_js(Some(trace))));
    }
    js::object(&fields)
}

pub(crate) async fn saga(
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
        saga.run.apply(&JsValue::UNDEFINED, &Array::of5(&key, &input, &fx, run.value(), &cause))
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
