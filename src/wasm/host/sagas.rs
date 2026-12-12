//! Saga runs through a host: start one, read where it is, wait for its
//! result, signal it.

use super::{JsHost, parent_span};
use crate::block::Name;
use crate::dynamic::Val;
use crate::host::SagaError;
use crate::wasm::js::{self, has, invalid};
use crate::wasm::shapes::{self, failed, js, ok};
use crate::wasm::value::JsVal;
use js_sys::Promise;
use wasm_bindgen::prelude::*;

impl JsHost {
    /// A saga the model runs, by its name, and a run's key.
    fn run_of(&self, saga: &JsValue, key: &JsValue, what: &str) -> Result<(Name, String), JsValue> {
        let saga = js::string(saga, &format!("{what}'s saga"))?;
        let saga = self.def.saga(&saga)?.name.clone();
        Ok((saga, js::key(key, &format!("{what}'s key"))?))
    }
}

#[wasm_bindgen(js_class = Host)]
impl JsHost {
    /// Start a run of a saga under a key, unless one runs there already
    /// (starting it twice runs it once, with the first input): `{saga,
    /// key}`. It runs as the host settles, given none of the host's services.
    /// `options`: `parentSpan`, the span its run links to.
    ///
    /// # Errors
    /// `INVALID`: a saga the model does not have, or `options.services`.
    pub fn start(
        &self,
        saga: &JsValue,
        key: &JsValue,
        input: &JsValue,
        options: &JsValue,
    ) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let (saga, key) = self.run_of(saga, key, "start")?;
            if has(options, "services") {
                return Err(invalid(
                    "options.services: a host gives a saga run no services: its handler gives each command it sends what it needs",
                ));
            }
            let input = Val::new(JsVal::from_js(input)?);
            let span = parent_span(options)?;
            let started = host.start_on(&saga, &key, input, span.as_ref()).map_err(js::defect)?;
            Ok(js::object(&[("saga", started.saga.as_str().into()), ("key", started.key.into())]))
        })
    }

    /// Where the run of a saga under a key is: `{_tag: "NotStarted" |
    /// "Running" | "Interrupted"}`, `{_tag: "Completed", result}`, `{_tag: "Rejected",
    /// rejection}` or `{_tag: "Died", defect}`.
    ///
    /// # Errors
    /// `INVALID`: a saga the model does not have.
    pub fn status(&self, saga: &JsValue, key: &JsValue) -> Result<JsValue, JsValue> {
        let host = self.host()?;
        let (saga, key) = self.run_of(saga, key, "status")?;
        shapes::saga_status(host.status_on(&saga, &key).map_err(js::defect)?)
    }

    /// Wait for the run of a saga under a key to end, started or not yet: a
    /// promise of `{ok: true, value}` (its output) or `{ok: false, error}`
    /// (its rejection). It ends as the host settles: await it beside
    /// `settle`, or after it. It rejects with `DEFECT` when the run dies,
    /// and `INTERRUPTED` when it was interrupted.
    pub fn result(&self, saga: &JsValue, key: &JsValue) -> Promise {
        let asked = self.live().and_then(|host| Ok((host, self.run_of(saga, key, "result")?)));
        let (host, (saga, key)) = match asked {
            Ok(asked) => asked,
            Err(error) => return Promise::reject(&error),
        };
        self.driven(Box::pin(async move {
            match host.result_on(&saga, &key).await {
                Ok(output) => Ok(ok(js(&output)?)),
                Err(SagaError::Rejected(rejection)) => Ok(failed(js(&rejection)?)),
                Err(died @ SagaError::Died(_)) => Err(js::defect(died)),
                Err(SagaError::NotInModel(why)) => Err(js::defect(why)),
                Err(SagaError::Defect(defect)) => Err(js::defect(defect)),
                Err(interrupted @ SagaError::Interrupted) => Err(js::interrupted(interrupted)),
            }
        }))
    }

    /// Complete a signal the run of a saga under a key waits for, or will.
    /// The run goes on as the host settles.
    ///
    /// # Errors
    /// `INVALID`: a saga the model does not have.
    pub fn signal(
        &self,
        saga: &JsValue,
        key: &JsValue,
        signal: &JsValue,
        value: &JsValue,
    ) -> Result<(), JsValue> {
        self.running(|host| {
            let (saga, key) = self.run_of(saga, key, "signal")?;
            let signal = Name::from(js::string(signal, "signal's signal")?);
            let value = Val::new(JsVal::from_js(value)?);
            host.signal_on(&saga, &key, &signal, value).map_err(js::defect)
        })
    }

    /// Interrupt the run of a saga under a key (upstream's `run.interrupt`):
    /// it stops where it waits as the host settles, and ends
    /// `{_tag: "Interrupted"}`. A run not started, or already ended, is left
    /// as it is.
    ///
    /// # Errors
    /// `INVALID`: a saga the model does not have.
    pub fn interrupt(&self, saga: &JsValue, key: &JsValue) -> Result<(), JsValue> {
        self.running(|host| {
            let (saga, key) = self.run_of(saga, key, "interrupt")?;
            host.interrupt_on(&saga, &key).map_err(js::defect)
        })
    }
}
