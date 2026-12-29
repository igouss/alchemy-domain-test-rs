use super::JsHost;
use crate::host::HostError;
use crate::wasm::js::{self, invalid};
use crate::wasm::shapes::{self, failed};
use js_sys::{Array, Promise};
use std::time::Duration;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_class = Host)]
impl JsHost {
    /// The time on its clock, in epoch milliseconds.
    ///
    /// # Errors
    /// `INVALID`: the host is closed, or the time is past a JS number's integers.
    pub fn now(&self) -> Result<JsValue, JsValue> {
        let _busy = self.enter()?;
        js::int(self.host()?.now().millis())
    }

    /// Set the clock (epoch millis, or an RFC 3339 string): `{ok: true}`, or
    /// `{ok: false, error: {_tag: "ClockMovedBack", now, at}}` for a time
    /// earlier than now. Nothing falls due until the host settles.
    ///
    /// # Errors
    /// `INVALID`: not a time.
    #[wasm_bindgen(js_name = setClock)]
    pub fn set_clock(&self, at: &JsValue) -> Result<JsValue, JsValue> {
        let _busy = self.enter()?;
        let host = self.host()?;
        let at = shapes::time(at, "setClock's time")?;
        Ok(match host.set_clock(at) {
            Ok(()) => shapes::done(),
            Err(HostError::ClockMovedBack { now, at }) => failed(js::object(&[
                ("_tag", "ClockMovedBack".into()),
                ("now", js::int(now.millis())?),
                ("at", js::int(at.millis())?),
            ])),
            Err(error) => return Err(js::defect(error)),
        })
    }

    /// Move the clock forward by this many milliseconds. Nothing falls due
    /// until the host settles.
    ///
    /// # Errors
    /// `INVALID`: not a duration.
    pub fn advance(&self, by: &JsValue) -> Result<(), JsValue> {
        let _busy = self.enter()?;
        let host = self.host()?;
        host.advance(Duration::from_millis(js::millis(by, "advance's duration")?));
        Ok(())
    }

    /// When the next thing falls due, in epoch millis: the earliest
    /// scheduled command, a saga's sleep, or a wait's timeout; `undefined`
    /// when nothing waits on the clock.
    ///
    /// # Errors
    /// `INVALID`: the host is closed, or the time is past a JS number's integers.
    #[wasm_bindgen(js_name = nextWake)]
    pub fn next_wake(&self) -> Result<JsValue, JsValue> {
        let _busy = self.enter()?;
        (self.host()?.next_wake()).map_or(Ok(JsValue::UNDEFINED), |at| js::int(at.millis()))
    }

    /// Run the model until it is idle: fire what is due on the clock, then
    /// run every ready policy reaction, saga step and scheduled command in
    /// the order it was queued, awaiting the adapters' calls. A promise of
    /// `undefined`. What fails on the way is kept: see `failures` and
    /// `deaths`.
    pub fn settle(&self) -> Promise {
        if self.busy.get() {
            return Promise::reject(&invalid(
                "cannot call the host synchronously from inside a model or telemetry callback",
            ));
        }
        let host = match self.live() {
            Ok(host) => host,
            Err(error) => return Promise::reject(&error),
        };
        self.driven(Box::pin(async move {
            match host.settle().await {
                Ok(()) => Ok(JsValue::UNDEFINED),
                Err(HostError::Faulted(fault)) => Err(js::error_of(&fault)),
                Err(reentered @ HostError::Reentered) => Err(invalid(reentered)),
                Err(error) => Err(js::defect(error)),
            }
        }))
    }

    /// Every failure of the run so far, oldest first, as text: a policy's
    /// reaction, a scheduled command or a projection's handler that died, a
    /// view or a projection that broke its declaration.
    ///
    /// # Errors
    /// `INVALID`: the host is closed.
    pub fn failures(&self) -> Result<Array, JsValue> {
        let _busy = self.enter()?;
        Ok((self.host()?.failures().iter())
            .map(|failure| JsValue::from(failure.to_string()))
            .collect())
    }

    /// Every saga run that died so far, oldest first: `[{saga, key, defect}]`
    /// (`defect` as `fx.status` answers it).
    ///
    /// # Errors
    /// `INVALID`: the host is closed.
    pub fn deaths(&self) -> Result<Array, JsValue> {
        let _busy = self.enter()?;
        Ok((self.host()?.deaths().iter())
            .map(|death| {
                js::object(&[
                    ("saga", death.saga.as_str().into()),
                    ("key", death.key.as_str().into()),
                    ("defect", shapes::defect(&death.defect)),
                ])
            })
            .collect())
    }

    /// Every event committed so far, in the order they were: `[{stream, seq}]`.
    ///
    /// # Errors
    /// `INVALID`: the host is closed.
    pub fn commits(&self) -> Result<Array, JsValue> {
        let _busy = self.enter()?;
        (self.host()?.commits().iter())
            .map(|commit| {
                Ok(js::object(&[
                    ("stream", commit.stream.to_string().into()),
                    ("seq", js::int(commit.seq)?),
                ]))
            })
            .collect()
    }
}
