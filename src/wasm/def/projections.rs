use super::{Handlers, Sources};
use crate::block::{Name, Origin};
use crate::wasm::js::{self, get, invalid};
use js_sys::Function;
use wasm_bindgen::JsValue;

pub(crate) struct ProjectionDef {
    pub name: Name,
    pub from: Vec<Origin>,
    /// The tags of the events it consumes; every event when `None`.
    pub on: Option<Vec<String>>,
    /// As a view's `keyOf`: by event tag or source name, a function or
    /// routes; the source's id without an entry.
    pub key_of: Option<Handlers>,
    pub writes: Vec<Name>,
    /// `(inputs)` to what it writes for each input: `[{stream, event}]`
    /// appends, `[{stream, events}]` replaces what it appended for the input.
    pub project: Function,
    /// `(rewritten)`, a run of inputs a rewrite changed, to what it writes for
    /// each, as `project` answers; `None` when it has no `rewrite` handler.
    pub rewrite: Option<Function>,
    /// `(run)` to whether that run follows rewrites with `rewrite`; `None`:
    /// every run does.
    pub follows_rewrites: Option<Function>,
    /// `(run)` to that run's batch, the most inputs of a key at once; `None`: 1.
    pub batch: Option<Function>,
}

pub(crate) struct StreamDef {
    pub name: Name,
}

pub(super) fn read_streams(def: &JsValue) -> Result<Vec<StreamDef>, JsValue> {
    let mut streams = Vec::new();
    for s in js::list(&get(def, "streams"), "streams")? {
        streams
            .push(StreamDef { name: Name::from(js::string(&get(&s, "name"), "a stream's name")?) });
    }
    Ok(streams)
}

pub(super) fn read_projections(
    def: &JsValue,
    sources: &Sources,
) -> Result<Vec<ProjectionDef>, JsValue> {
    let mut projections = Vec::new();
    for p in js::list(&get(def, "projections"), "projections")? {
        let projection = Name::from(js::string(&get(&p, "name"), "a projection's name")?);
        let what = |field: &str| format!("{projection}.{field}");
        let from = sources.list(&get(&p, "from"), &what("from"))?;
        let writes =
            js::strings(&get(&p, "writes"), &what("writes"))?.into_iter().map(Name::from).collect();
        let rewrite = js::optional_function(&get(&p, "rewrite"), &what("rewrite"))?;
        let follows_rewrites =
            js::optional_function(&get(&p, "followsRewrites"), &what("followsRewrites"))?;
        if follows_rewrites.is_some() && rewrite.is_none() {
            return Err(invalid(format!(
                "{}: {projection} has no rewrite handler",
                what("followsRewrites")
            )));
        }
        projections.push(ProjectionDef {
            name: projection.clone(),
            from,
            on: js::optional_strings(&get(&p, "on"), &what("on"))?,
            key_of: Handlers::read(&get(&p, "keyOf"), &what("keyOf"))?,
            writes,
            project: js::function(&get(&p, "project"), &what("project"))?,
            rewrite,
            follows_rewrites,
            batch: js::optional_function(&get(&p, "batch"), &what("batch"))?,
        });
    }
    Ok(projections)
}
