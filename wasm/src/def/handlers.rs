//! Callbacks as a definition gives them: one function, or an object of them.

use crate::js::{self, get, invalid};
use js_sys::{Function, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};

/// A callback given as one function, or as an object of functions by tag.
pub enum Callback {
    Function(Function),
    ByTag(Object),
}

impl Callback {
    pub(super) fn read(value: &JsValue, what: &str) -> Result<Callback, JsValue> {
        if let Some(function) = value.dyn_ref::<Function>() {
            Ok(Callback::Function(function.clone()))
        } else if value.is_object() {
            Ok(Callback::ByTag(value.clone().unchecked_into()))
        } else {
            Err(invalid(format!(
                "{what} must be a function, or an object of functions by tag, not {}",
                js::describe(value)
            )))
        }
    }

    /// Call the function for this tag; `None` when there is none.
    pub fn call(&self, tag: Option<&str>, args: &[JsValue]) -> Option<Result<JsValue, JsValue>> {
        let function = match self {
            Callback::Function(function) => function.clone(),
            Callback::ByTag(cases) => get(cases, tag?).dyn_into::<Function>().ok()?,
        };
        let args: js_sys::Array = args.iter().collect();
        Some(Reflect::apply(&function, &JsValue::UNDEFINED, &args))
    }
}

/// Handlers as upstream's views take them: one function, or an object by
/// event tag or source name whose values are functions, or objects of
/// functions by route.
pub enum Handlers {
    Function(Function),
    Map(Object),
}

impl Handlers {
    pub(super) fn read(value: &JsValue, what: &str) -> Result<Option<Handlers>, JsValue> {
        if value.is_undefined() || value.is_null() {
            Ok(None)
        } else if let Some(function) = value.dyn_ref::<Function>() {
            Ok(Some(Handlers::Function(function.clone())))
        } else if value.is_object() {
            Ok(Some(Handlers::Map(value.clone().unchecked_into())))
        } else {
            Err(invalid(format!(
                "{what} must be a function, or an object of handlers by event tag or source, not {}",
                js::describe(value)
            )))
        }
    }

    /// Each entry given as routes (an object of functions by route): its
    /// key, and the routes.
    pub(super) fn routed(&self) -> Vec<(String, Vec<String>)> {
        let Handlers::Map(map) = self else {
            return Vec::new();
        };
        Object::keys(map)
            .iter()
            .filter_map(|key| key.as_string())
            .filter_map(|key| {
                let entry = get(map, &key);
                (entry.is_object() && !entry.is_function()).then(|| {
                    let routes = Object::keys(entry.unchecked_ref::<Object>());
                    (
                        key,
                        routes
                            .iter()
                            .filter_map(|route| route.as_string())
                            .collect(),
                    )
                })
            })
            .collect()
    }

    /// Whether its entry for `key` has the route `route`.
    pub(super) fn routes_to(&self, key: &str, route: &str) -> bool {
        let Handlers::Map(map) = self else {
            return false;
        };
        let entry = get(map, key);
        entry.is_object() && !entry.is_function() && !get(&entry, route).is_undefined()
    }

    /// The entry for an event: by its tag, else by its source's name.
    fn entry(&self, tag: Option<&str>, source: &str) -> JsValue {
        match self {
            Handlers::Function(function) => function.clone().into(),
            Handlers::Map(map) => {
                let by_tag = tag.map_or(JsValue::UNDEFINED, |tag| get(map, tag));
                if by_tag.is_undefined() || by_tag.is_null() {
                    get(map, source)
                } else {
                    by_tag
                }
            }
        }
    }

    /// The tags of the events from `source` it has an entry for: `None`
    /// for every event (one function for all, or an entry by the source's
    /// name); otherwise each key of its map, as upstream's `handlers[tag]`.
    pub fn tags_for(&self, source: &str) -> Option<Vec<String>> {
        match self {
            Handlers::Function(_) => None,
            Handlers::Map(map) => {
                let entry = get(map, source);
                if !(entry.is_undefined() || entry.is_null()) {
                    return None;
                }
                Some(
                    Object::keys(map)
                        .iter()
                        .filter_map(|key| key.as_string())
                        .filter(|key| {
                            let entry = get(map, key);
                            !(entry.is_undefined() || entry.is_null())
                        })
                        .collect(),
                )
            }
        }
    }

    /// The entry for an event, as it is: a function, or routes.
    pub fn routes(&self, tag: Option<&str>, source: &str) -> JsValue {
        self.entry(tag, source)
    }

    /// upstream's `pick`: the function for an event (and its route, if routed).
    pub fn pick(&self, tag: Option<&str>, source: &str, route: Option<&str>) -> Option<Function> {
        let entry = self.entry(tag, source);
        if let Some(function) = entry.dyn_ref::<Function>() {
            return Some(function.clone());
        }
        if entry.is_object() {
            return get(&entry, route?).dyn_into::<Function>().ok();
        }
        None
    }
}
