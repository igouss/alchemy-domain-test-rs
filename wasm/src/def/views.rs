//! The views.

use super::{Handlers, SourceDef, Sources, unique};
use crate::js::{self, get, invalid};
use crate::value::JsVal;
use alchemy_domain_test::dynamic::Name;
use wasm_bindgen::JsValue;

pub struct ViewDef {
    pub name: Name,
    /// `None` for a view without state: it only emits events.
    pub initial: Option<JsVal>,
    pub from: Vec<SourceDef>,
    pub key_of: Option<Handlers>,
    pub evolve: Option<Handlers>,
    pub emit: Option<Handlers>,
    /// The tags of the events it declares; every event it folds, when `None`.
    pub events: Option<Vec<String>>,
}

impl ViewDef {
    /// The tags of the events it takes from the source named `source`
    /// (upstream's `consumes`): those it has an `evolve` or `emit`
    /// handler for, or declares; `None` for every event, when a handler
    /// takes them all.
    pub fn on(&self, source: &str) -> Option<Vec<String>> {
        let mut tags = Vec::new();
        for handlers in [&self.evolve, &self.emit].into_iter().flatten() {
            tags.extend(handlers.tags_for(source)?);
        }
        tags.extend(self.events.iter().flatten().cloned());
        Some(tags)
    }
}

/// The views, with their names as `sources` holds them.
pub(super) fn read_views(
    view_defs: &[JsValue],
    sources: &Sources,
) -> Result<Vec<ViewDef>, JsValue> {
    let mut views = Vec::new();
    for (v, view) in view_defs.iter().zip(&sources.views) {
        let what = |field: &str| format!("{view}.{field}");
        let mut from = Vec::new();
        for source in js::strings(&get(v, "from"), &what("from"))? {
            match sources.at(&source) {
                Some(at) => from.push(at),
                None => {
                    return Err(invalid(format!(
                        "the view {view} folds {source}, which is not an aggregate or a view of the model"
                    )));
                }
            }
        }
        let key_of = Handlers::read(&get(v, "keyOf"), &what("keyOf"))?;
        let evolve = Handlers::read(&get(v, "evolve"), &what("evolve"))?;
        let emit = Handlers::read(&get(v, "emit"), &what("emit"))?;
        // Route-keyed handlers need the same routes in keyOf (upstream's `UnmatchedRoute`).
        for (field, handlers) in [("evolve", &evolve), ("emit", &emit)] {
            for (name, routes) in handlers.iter().flat_map(Handlers::routed) {
                if let Some(route) = routes
                    .iter()
                    .find(|route| !key_of.as_ref().is_some_and(|k| k.routes_to(&name, route)))
                {
                    return Err(invalid(format!(
                        "{view}.{field}.{name}.{route} has no matching route in keyOf.{name}"
                    )));
                }
            }
        }
        let initial = get(v, "initial");
        let events = get(v, "events");
        views.push(ViewDef {
            name: Name::new(view),
            initial: if initial.is_undefined() {
                None
            } else {
                Some(JsVal::from_js(&initial)?)
            },
            from,
            key_of,
            evolve,
            emit,
            events: if events.is_undefined() {
                None
            } else {
                Some(js::strings(&events, &what("events"))?)
            },
        });
    }
    unique(
        &views.iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
        "views",
    )?;
    Ok(views)
}
