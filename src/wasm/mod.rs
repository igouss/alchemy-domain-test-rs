//! The JavaScript binding (feature `wasm`): the Story runtime, compiled to WebAssembly for models
//! defined in JavaScript. wasm/ builds it into the npm package. It is not for Rust callers: its
//! items are `pub` because wasm-bindgen exports only `pub` items, and each is an export of the
//! package. See wasm/README.md for the API and the design.

mod adapters;
mod callbacks;
mod def;
mod dialect;
mod driven;
mod host;
mod js;
mod run;
mod run_handle;
mod sealed;
mod shapes;
mod spec;
mod steps;
mod task;
mod telemetry;
mod value;

use std::sync::OnceLock;
use wasm_bindgen::prelude::*;

pub use driven::Driven;
pub use host::JsHost;
pub use task::Fx;

/// The message of a panic: after one, the module is unusable.
static PANICKED: OnceLock<String> = OnceLock::new();

#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| {
        let message = info.to_string();
        js::record_panic(&message);
        let _ = PANICKED.set(message);
    }));
}

/// Fail when an earlier panic left the module unusable.
pub(crate) fn poisoned() -> Result<(), JsValue> {
    match PANICKED.get() {
        Some(message) => Err(js::make_error(
            "PANIC",
            &format!(
                "alchemy-domain-test-wasm panicked, and cannot be used again (load a fresh instance): {message}"
            ),
        )),
        None => Ok(()),
    }
}

/// A model, defined with `defineModel`.
#[wasm_bindgen(js_name = Model)]
pub struct JsModel {
    defined: def::Defined,
}

impl std::fmt::Debug for JsModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsModel").field("name", &self.defined.def.name).finish_non_exhaustive()
    }
}

#[wasm_bindgen(js_class = Model)]
impl JsModel {
    /// The name its definition gave the model.
    #[must_use]
    #[wasm_bindgen(getter)]
    pub fn name(&self) -> String {
        self.defined.def.name.clone()
    }
}

/// Define a model: aggregates, views, policies, sagas and external systems,
/// with their callbacks. Throws when the definition is not well formed, or
/// uses something the port does not have.
///
/// # Errors
/// An `Error` with a `code`: `INVALID`, `NOT_PORTED` or `PANIC`.
#[wasm_bindgen(js_name = defineModel)]
pub fn define_model(definition: &JsValue) -> Result<JsModel, JsValue> {
    poisoned()?;
    let defined = def::Defined::new(definition);
    // A callback may have panicked in a nested call, and the error been caught.
    poisoned()?;
    Ok(JsModel { defined: defined? })
}

/// Run a story on a model: a promise of `{ok: true}` or `{ok: false, failure}`.
/// It rejects (with a `code`) when the story cannot be run at all.
#[wasm_bindgen(js_name = runStory)]
pub fn run_story(model: &JsModel, options: &JsValue, steps: &JsValue) -> js_sys::Promise {
    run::run_story(&model.defined, options, steps)
}

/// Build a host of a model: the model run outside a story, driven by its
/// caller. See wasm/docs/the-api/create-host.md for its options.
///
/// # Errors
/// An `Error` with a `code`: `INVALID`, `CALLBACK` or `PANIC`.
#[wasm_bindgen(js_name = createHost)]
pub fn create_host(model: &JsModel, options: &JsValue) -> Result<JsHost, JsValue> {
    poisoned()?;
    host::create(&model.defined, options)
}

#[derive(Clone, Copy)]
enum GroupOrder {
    Any,
    In,
}

impl GroupOrder {
    const fn as_str(self) -> &'static str {
        match self {
            GroupOrder::Any => "any",
            GroupOrder::In => "in",
        }
    }
}

fn group(order: GroupOrder, items: js_sys::Array) -> JsValue {
    js::object(&[("~order", order.as_str().into()), ("items", items.into())])
}

/// Events a `Then` step expects in any order.
#[must_use]
#[wasm_bindgen(js_name = anyOrder)]
pub fn any_order(items: js_sys::Array) -> JsValue {
    group(GroupOrder::Any, items)
}

/// Events a `Then` step expects in this order (inside an `anyOrder`).
#[must_use]
#[wasm_bindgen(js_name = inOrder)]
pub fn in_order(items: js_sys::Array) -> JsValue {
    group(GroupOrder::In, items)
}
