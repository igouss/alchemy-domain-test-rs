//! Running a story: a future JavaScript drives, and its outcome.

use crate::dynamic::Halt;
use crate::story::{StepStatus, StoryFailure};
use crate::wasm::def::Defined;
use crate::wasm::driven::Driven;
use crate::wasm::js;
use crate::wasm::shapes;
use crate::wasm::steps;
use crate::wasm::telemetry::Telemetry;
use js_sys::{Array, Object, Promise, Reflect};
use wasm_bindgen::prelude::*;

/// Start a story: a future of its outcome, `{ok: true}` or `{ok: false,
/// failure}`, which rejects with a callback's error.
///
/// # Errors
/// The options or the steps are not well formed.
pub(crate) fn start(
    defined: &Defined,
    options: &JsValue,
    steps: &JsValue,
) -> Result<Driven, JsValue> {
    let model = steps::configure(defined, options)?;
    let (model, telemetry) = Telemetry::read(options)?.in_memory(model);
    let story = steps::build(&defined.def, steps);
    crate::wasm::poisoned()?;
    let story = story?;
    let running = async move {
        match story.run_on(&model).await {
            Ok(()) => Ok(outcome(Ok(()))),
            Err(Halt::Failed(failure)) => Ok(outcome(Err(failure))),
            // A callback failed: the run rejects with its error.
            Err(Halt::Faulted(fault)) => Err(js::error_of(&fault)),
            // Its handlers, as a run built them, refuse the model.
            Err(Halt::Refused(error)) => Err(js::invalid(error)),
        }
    };
    Ok(Driven::new(Box::pin(running), telemetry))
}

/// Run a story: a promise of its outcome.
pub(crate) fn run_story(defined: &Defined, options: &JsValue, steps: &JsValue) -> Promise {
    match crate::wasm::poisoned().and_then(|()| start(defined, options, steps)) {
        Ok(run) => js::drive(run),
        Err(error) => Promise::reject(&error),
    }
}

fn status(status: StepStatus) -> &'static str {
    match status {
        StepStatus::Passed => "passed",
        StepStatus::Failed => "failed",
        StepStatus::NotRun => "not-run",
    }
}

fn strings(items: &[String]) -> JsValue {
    items.iter().map(|item| JsValue::from_str(item)).collect::<Array>().into()
}

/// `{ok: true}`, or `{ok: false, failure}` with the library's `StoryFailure`.
pub(crate) fn outcome(result: Result<(), StoryFailure>) -> JsValue {
    let failure = match result {
        Ok(()) => return shapes::done(),
        Err(failure) => failure,
    };
    let steps: Array = failure
        .steps()
        .iter()
        .map(|step| {
            js::object(&[
                ("step", JsValue::from(step.step)),
                ("kind", step.kind.as_str().into()),
                ("status", status(step.status).into()),
                ("summary", step.summary.as_str().into()),
            ])
        })
        .collect();
    let events = Object::new();
    for (stream, tags) in failure.events() {
        let _ = Reflect::set(&events, &stream.to_string().into(), &strings(tags));
    }
    js::object(&[
        ("ok", false.into()),
        (
            "failure",
            js::object(&[
                ("step", JsValue::from(failure.step())),
                ("reason", failure.reason().into()),
                ("message", failure.to_string().into()),
                ("steps", steps.into()),
                ("events", events.into()),
                ("order", strings(failure.order())),
            ]),
        ),
    ])
}
