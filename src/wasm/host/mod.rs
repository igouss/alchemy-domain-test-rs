//! A model run outside a story, driven from JavaScript: `createHost` and the `Host` class over the
//! library's `Host`, built from the same model `runStory` runs, with the same adapters and
//! telemetry.

mod clock;
mod commands;
mod reads;
mod revisions;
mod sagas;

use crate::block::StreamRef;
use crate::host::{Caller, Host, HostError};
use crate::telemetry::SpanContext;
use crate::wasm::adapters;
use crate::wasm::def::{Defined, ModelDef};
use crate::wasm::driven::{Driven, Running};
use crate::wasm::js::{self, get, has, invalid};
use crate::wasm::shapes;
use crate::wasm::telemetry::{self, Failed, Telemetry};
use js_sys::Promise;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;

struct BusyGuard<'a>(&'a Cell<bool>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// A model running outside a story: see wasm/docs/the-api/create-host.md.
/// Every method takes `&self`, so an adapter or a handler may call the host
/// while it settles.
#[wasm_bindgen(js_name = Host)]
pub struct JsHost {
    def: Rc<ModelDef>,
    /// The host, until it is closed. A settle, or a wait for a saga run's
    /// result, holds it too while its promise is pending.
    host: RefCell<Option<Rc<Host>>>,
    /// What a telemetry function failed with: every later operation that
    /// runs the model fails with it.
    telemetry: Failed,
    /// Set while a synchronous host call or `Driven::poll` slice runs, so
    /// reentrant JS callbacks fail cleanly instead of poisoning `PANICKED`.
    busy: Rc<Cell<bool>>,
}

impl std::fmt::Debug for JsHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsHost").field("model", &self.def.name).finish_non_exhaustive()
    }
}

/// Whether the host traces each view's fold: `options.telemetry.views`
/// (upstream's `telemetry: { views }` as a model is hosted), `true` unless
/// it says `false`.
fn traces_views(options: &JsValue) -> Result<bool, JsValue> {
    let views = get(&get(options, "telemetry"), "views");
    if views.is_undefined() {
        return Ok(true);
    }
    views.as_bool().ok_or_else(|| invalid("options.telemetry.views: true or false"))
}

/// The span a call is made in, if its options name one: `parentSpan`.
fn parent_span(options: &JsValue) -> Result<Option<SpanContext>, JsValue> {
    let parent = get(options, "parentSpan");
    if parent.is_undefined() { Ok(None) } else { telemetry::context_of(&parent).map(Some) }
}

/// Build a host of a model: see wasm/docs/the-api/create-host.md.
///
/// # Errors
/// `INVALID` for options of the wrong shape (or `stub`: a host answers no
/// call itself), `CALLBACK` when `build` throws, `PANIC`.
pub(crate) fn create(defined: &Defined, options: &JsValue) -> Result<JsHost, JsValue> {
    let def = &defined.def;
    if has(options, "stub") {
        return Err(invalid(
            "options.stub: a host stubs nothing (no story answers its calls): give each operation the model calls an adapter",
        ));
    }
    let mut builder = Host::builder(defined.model.clone());
    for (operation, adapter) in adapters::read(def, options, &vec![false; def.operations.len()])? {
        builder = builder.adapt_operation(&operation, adapter);
    }
    for (key, value) in shapes::services(&get(options, "services"), "options.services")? {
        builder = builder.provide_named(def.service(&key), value);
    }
    let start = get(options, "start");
    if !start.is_undefined() {
        builder = builder.start(shapes::time(&start, "options.start")?);
    }
    let builder = builder.trace_views(traces_views(options)?);
    let (builder, telemetry) = Telemetry::read(options)?.host(builder);
    // The handlers' factories (the model's `build`) run here.
    let built = builder.build();
    crate::wasm::poisoned()?;
    if let Some(error) = telemetry.error() {
        return Err(error);
    }
    Ok(JsHost {
        def: def.clone(),
        host: RefCell::new(Some(Rc::new(built.map_err(|unbuilt| match unbuilt {
            HostError::Faulted(fault) => js::error_of(&fault),
            refused => js::invalid(refused),
        })?))),
        telemetry,
        busy: Rc::new(Cell::new(false)),
    })
}

impl JsHost {
    fn enter(&self) -> Result<BusyGuard<'_>, JsValue> {
        if self.busy.replace(true) {
            return Err(invalid(
                "cannot call the host synchronously from inside a model or telemetry callback",
            ));
        }
        Ok(BusyGuard(&self.busy))
    }

    fn host(&self) -> Result<Rc<Host>, JsValue> {
        crate::wasm::poisoned()?;
        self.host.borrow().clone().ok_or_else(|| invalid("the host is closed"))
    }

    fn telemetry_failed(&self) -> Result<(), JsValue> {
        self.telemetry.error().map_or(Ok(()), Err)
    }

    /// The host, for an operation that runs the model's code or records
    /// telemetry: refused once a telemetry function failed.
    fn live(&self) -> Result<Rc<Host>, JsValue> {
        let host = self.host()?;
        self.telemetry_failed()?;
        Ok(host)
    }

    /// Run an operation that runs the model's code or records telemetry. A
    /// panic or a telemetry function that failed on the way fails it.
    fn running<T>(
        &self,
        operation: impl FnOnce(&Host) -> Result<T, JsValue>,
    ) -> Result<T, JsValue> {
        let _busy = self.enter()?;
        let host = self.live()?;
        let done = operation(&host);
        crate::wasm::poisoned()?;
        self.telemetry_failed()?;
        done
    }

    fn driven(&self, running: Running) -> Promise {
        js::drive(Driven::new_with_busy(running, self.telemetry.clone(), Some(self.busy.clone())))
    }

    /// Who makes a call, as its options say: `services` (`{key: value}`)
    /// over the host's, and `parentSpan`, the span it is made in.
    fn caller(&self, options: &JsValue, what: &str) -> Result<Caller, JsValue> {
        let mut caller = Caller::new();
        let services = shapes::services(&get(options, "services"), &format!("{what}'s services"))?;
        for (key, value) in services {
            caller = caller.provide_named(self.def.service(&key), value);
        }
        match parent_span(options)? {
            Some(span) => Ok(caller.within(span)),
            None => Ok(caller),
        }
    }

    /// An aggregate instance a call names: its stream.
    fn instance(
        &self,
        aggregate: &JsValue,
        id: &JsValue,
        what: &str,
    ) -> Result<StreamRef, JsValue> {
        self.def.instance(
            &js::string(aggregate, &format!("{what}'s aggregate"))?,
            js::key(id, &format!("{what}'s id"))?,
        )
    }
}

#[wasm_bindgen(js_class = Host)]
impl JsHost {
    /// End the host: release what the model's handlers hold (`release`).
    /// Every later call throws `INVALID`.
    ///
    /// # Errors
    /// `INVALID` when it is closed already, or while a `settle` or a
    /// `result` it returned is pending; the error of a `release` that threw.
    pub fn close(&self) -> Result<(), JsValue> {
        let _busy = self.enter()?;
        crate::wasm::poisoned()?;
        let Some(host) = self.host.borrow_mut().take() else {
            return Err(invalid("the host is closed already"));
        };
        match Rc::try_unwrap(host) {
            Ok(host) => {
                let closed = host.close();
                crate::wasm::poisoned()?;
                closed.map_err(|fault| js::error_of(&fault))
            }
            Err(host) => {
                *self.host.borrow_mut() = Some(host);
                Err(invalid(
                    "the host is settling, or a saga run's result is awaited: close it once those promises settle",
                ))
            }
        }
    }
}
