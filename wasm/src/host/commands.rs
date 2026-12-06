//! Commands through a host: send one, schedule one, cancel a schedule.

use super::JsHost;
use crate::js::{self, get};
use crate::shapes;
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Val;
use alchemy_domain_test::host::{DynHost, ScheduleError, SendError, SendOptions};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_class = Host)]
impl JsHost {
    /// Send a command to what decides it: `{ok: true, value: reply, stream,
    /// version, events, commits}`, or `{ok: false, error}` with its
    /// rejection or `{_tag: "CommandIdReused", commandId}`. `options`:
    /// `commandId` (sent again under it, it answers its first receipt),
    /// `services`, `parentSpan`. What it causes runs as the host settles.
    ///
    /// # Errors
    /// `INVALID`, `DEFECT` (nothing decides it, or what decides it died),
    /// a callback's error.
    pub fn send(&self, command: &JsValue, options: &JsValue) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let command = self.def.command(&JsVal::from_js(command)?)?;
            let command_id = get(options, "commandId");
            let options = SendOptions {
                command_id: if command_id.is_undefined() {
                    None
                } else {
                    Some(js::string(&command_id, "send's commandId")?)
                },
                caller: self.caller(options, "send")?,
            };
            match host.send_val(Val::new(command), options) {
                Ok(receipt) => shapes::receipt(Ok(receipt)),
                Err(SendError::Rejected(rejection)) => shapes::receipt(Err(rejection)),
                Err(SendError::CommandIdReused(reused)) => {
                    Ok(shapes::failed(shapes::reused(reused)))
                }
                Err(SendError::Defect(defect)) => Err(js::defect(defect)),
                Err(SendError::Faulted(fault)) => Err(js::error_of(&fault)),
            }
        })
    }

    /// Send a command later: `options` has `at` (epoch millis) or `after`
    /// (millis on the clock), and optionally `commandId` (scheduling under
    /// an id the instance has replaces that command), `services` and
    /// `parentSpan`. Answers `{commandId, at}`. It fires as the host settles
    /// once the clock reaches it.
    ///
    /// # Errors
    /// `INVALID`, `DEFECT` (a decision decides it), a callback's error.
    pub fn schedule(&self, command: &JsValue, options: &JsValue) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let command = self.def.command(&JsVal::from_js(command)?)?;
            let due = shapes::due(options, "schedule")?;
            let caller = self.caller(options, "schedule")?;
            match host.schedule_val(Val::new(command), due, &caller) {
                Ok(receipt) => Ok(js::object(&[
                    ("commandId", receipt.command_id.into()),
                    ("at", js::int(receipt.at.millis())),
                ])),
                Err(ScheduleError::Defect(defect)) => Err(js::defect(defect)),
                Err(ScheduleError::Faulted(fault)) => Err(js::error_of(&fault)),
            }
        })
    }

    /// Cancel a pending scheduled command on an instance by its id:
    /// `{ok: true}`, or `{ok: false, error: {_tag, aggregate, id,
    /// commandId}}` with `_tag` `AlreadyExecuted`, `AlreadyCancelled` or
    /// `NotScheduled`. `options`: `parentSpan`.
    ///
    /// # Errors
    /// `INVALID`: a name the model does not have.
    pub fn unschedule(
        &self,
        aggregate: &JsValue,
        id: &JsValue,
        command_id: &JsValue,
        options: &JsValue,
    ) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let (_, stream) = self.instance(aggregate, id, "unschedule")?;
            let command_id = js::string(command_id, "unschedule's commandId")?;
            let caller = self.caller(options, "unschedule")?;
            Ok(shapes::unscheduled(host.unschedule_on(
                &stream,
                &command_id,
                &caller,
            )))
        })
    }
}
