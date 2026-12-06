//! The projections, and the streams they write.

use super::{Handlers, SourceDef, Sources, tags, unique};
use crate::js::{self, get, invalid};
use alchemy_domain_test::dynamic::Name;
use js_sys::Function;
use wasm_bindgen::JsValue;

/// A projection: its sources, the events it consumes, how inputs are keyed,
/// the streams it writes, and its handler.
pub struct ProjectionDef {
    pub name: Name,
    pub from: Vec<SourceDef>,
    /// The tags of the events it consumes; every event when `None`.
    pub on: Option<Vec<String>>,
    /// As a view's `keyOf`: by event tag or source name, a function or
    /// routes; the source's id without an entry.
    pub key_of: Option<Handlers>,
    /// The streams it writes, by their place in the model's.
    pub writes: Vec<usize>,
    /// `(input)` to the entries it appends for that input, `[{stream, event}]`.
    pub project: Function,
    /// `(rewritten)` to the entries that take the place of those it appended
    /// for that input, `[{stream, events}]`; `None` when it has no `rewrite` handler.
    pub rewrite: Option<Function>,
    /// `(run)` to whether that run follows rewrites with `rewrite`; `None`:
    /// every run does.
    pub follows_rewrites: Option<Function>,
}

pub struct StreamDef {
    pub name: Name,
}

/// The streams.
pub(super) fn read_streams(def: &JsValue) -> Result<Vec<StreamDef>, JsValue> {
    let mut streams = Vec::new();
    for s in js::list(&get(def, "streams"), "streams")? {
        streams.push(StreamDef {
            name: Name::from(js::string(&get(&s, "name"), "a stream's name")?),
        });
    }
    unique(
        &streams.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
        "streams",
    )?;
    Ok(streams)
}

/// The projections, and the streams each writes.
pub(super) fn read_projections(
    def: &JsValue,
    sources: &Sources,
    streams: &[StreamDef],
) -> Result<Vec<ProjectionDef>, JsValue> {
    let mut projections = Vec::new();
    for p in js::list(&get(def, "projections"), "projections")? {
        let projection = Name::from(js::string(&get(&p, "name"), "a projection's name")?);
        let what = |field: &str| format!("{projection}.{field}");
        let from = sources.list(
            &get(&p, "from"),
            &what("from"),
            &format!("the projection {projection} consumes"),
        )?;
        let writes = get(&p, "writes");
        let writes = if writes.is_undefined() {
            Vec::new()
        } else {
            js::strings(&writes, &what("writes"))?
        };
        let writes = writes
            .iter()
            .map(|stream| {
                streams
                    .iter()
                    .position(|known| known.name == stream.as_str())
                    .ok_or_else(|| {
                        invalid(format!(
                            "the projection {projection} writes {stream}, which is not a stream of the model"
                        ))
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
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
            on: tags(&get(&p, "on"), &what("on"))?,
            key_of: Handlers::read(&get(&p, "keyOf"), &what("keyOf"))?,
            writes,
            project: js::function(&get(&p, "project"), &what("project"))?,
            rewrite,
            follows_rewrites,
        });
    }
    unique(
        &projections
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
        "projections",
    )?;
    Ok(projections)
}
