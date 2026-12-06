//! What a host reads: an instance's state, version and events, a view key,
//! a stream key's entries, and the answers of queries.

use super::JsHost;
use crate::js;
use crate::shapes::{self, failed, js, ok};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Val;
use alchemy_domain_test::host::{DynHost, QueryError};
use js_sys::Array;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_class = Host)]
impl JsHost {
    /// An instance's state now: its aggregate's `initial` when it recorded nothing.
    ///
    /// # Errors
    /// `INVALID`: an aggregate the model does not have.
    pub fn state(&self, aggregate: &JsValue, id: &JsValue) -> Result<JsValue, JsValue> {
        let host = self.host()?;
        let stream = self.instance(aggregate, id, "state")?;
        js(&host.state_on(&stream).map_err(js::defect)?)
    }

    /// The number of an instance's last event: 0 when it recorded nothing.
    ///
    /// # Errors
    /// `INVALID`: an aggregate the model does not have.
    pub fn version(&self, aggregate: &JsValue, id: &JsValue) -> Result<JsValue, JsValue> {
        let host = self.host()?;
        let stream = self.instance(aggregate, id, "version")?;
        js::int(host.version_on(&stream).map_err(js::defect)?)
    }

    /// The events an instance holds, oldest first: `[{seq, event}]`. A
    /// rewrite that removed events, or a compaction, leaves gaps in `seq`.
    ///
    /// # Errors
    /// `INVALID`: an aggregate the model does not have.
    pub fn events(&self, aggregate: &JsValue, id: &JsValue) -> Result<Array, JsValue> {
        let host = self.host()?;
        let stream = self.instance(aggregate, id, "events")?;
        (host.events_on(&stream).map_err(js::defect)?.iter())
            .map(|stored| {
                Ok(js::object(&[
                    ("seq", js::int(stored.seq)?),
                    ("event", js(&stored.event)?),
                ]))
            })
            .collect()
    }

    /// A view key's state now, or `undefined` when no event reached it.
    ///
    /// # Errors
    /// `INVALID`: a view the model does not have.
    pub fn view(&self, view: &JsValue, key: &JsValue) -> Result<JsValue, JsValue> {
        let host = self.host()?;
        let view = &self.def.view(&js::string(view, "view's view")?)?.name;
        let key = js::key(key, "view's key")?;
        match host.view_on(view, &key).map_err(js::defect)? {
            Some(state) => js(&state),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Every entry appended to a stream key so far, in order: `[{seq, at,
    /// event}]` (`at`: when the input it was appended for was recorded).
    ///
    /// # Errors
    /// `INVALID`: a stream the model does not have.
    pub fn entries(&self, stream: &JsValue, key: &JsValue) -> Result<Array, JsValue> {
        let host = self.host()?;
        let stream = &self
            .def
            .stream(&js::string(stream, "entries's stream")?)?
            .name;
        let key = js::key(key, "entries's key")?;
        (host.entries_on(stream, &key).map_err(js::defect)?.iter())
            .map(|entry| {
                Ok(js::object(&[
                    ("seq", js::int(entry.seq)?),
                    ("at", js::int(entry.at.millis())?),
                    ("event", js(&entry.event)?),
                ]))
            })
            .collect()
    }

    /// Ask a query its input: `{ok: true, value}` (a paged query's value is
    /// `{entries, cursor}`), or `{ok: false, error}` with its refusal of the
    /// caller. `options`: `after` and `take` (a paged query's page, as a
    /// `Query` step's), `services`, `parentSpan`.
    ///
    /// # Errors
    /// `INVALID`, `DEFECT` (its handler died), a callback's error.
    pub fn query(
        &self,
        query: &JsValue,
        input: &JsValue,
        options: &JsValue,
    ) -> Result<JsValue, JsValue> {
        self.running(|host| {
            let query = self.def.query(&js::string(query, "query's query")?)?;
            let input = Val::new(JsVal::from_js(input)?);
            let page = shapes::page(options, "query's options")?;
            let caller = self.caller(options, "query")?;
            match host.query_on(&query.name, &input, &page, &caller) {
                Ok(answer) => {
                    Ok(ok(shapes::answer(&answer, query.paged)
                        .map_err(|fault| js::error_of(&fault))?))
                }
                Err(QueryError::Rejected(rejection)) => Ok(failed(js(&rejection)?)),
                Err(QueryError::NotInModel(why)) => Err(js::defect(why)),
                Err(QueryError::Defect(defect)) => Err(js::defect(defect)),
                Err(QueryError::Faulted(fault)) => Err(js::error_of(&fault)),
            }
        })
    }
}
