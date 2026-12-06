//! A model's definition, read from JavaScript.

mod aggregates;
mod commands;
mod decisions;
mod externals;
mod handlers;
mod policies;
mod projections;
mod queries;
mod revisions;
mod sagas;
mod views;

pub use aggregates::AggregateDef;
pub use commands::Route;
pub use decisions::{DecisionDef, DecisionKeys};
pub use externals::OperationDef;
pub use handlers::{Callback, Handlers};
pub use policies::PolicyDef;
pub use projections::{ProjectionDef, StreamDef};
pub use queries::QueryDef;
pub use revisions::{CompactionDef, RewriteDef};
pub use sagas::SagaDef;
pub use views::ViewDef;

use crate::js::{self, get, invalid, not_ported};
use crate::spec;
use aggregates::{Aggregates, read_aggregates};
use alchemy_domain_test::dynamic::{Name, Origin};
use decisions::read_decisions;
use externals::read_operations;
use js_sys::Function;
use policies::read_policies;
use projections::{read_projections, read_streams};
use queries::read_queries;
use revisions::{read_compactions, read_rewrites};
use sagas::read_sagas;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use views::read_views;
use wasm_bindgen::JsValue;

/// What a view folds, a policy reacts to, or a projection consumes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SourceDef {
    Aggregate(usize),
    View(usize),
}

pub struct ModelDef {
    pub name: String,
    pub aggregates: Vec<AggregateDef>,
    pub views: Vec<ViewDef>,
    pub policies: Vec<PolicyDef>,
    pub projections: Vec<ProjectionDef>,
    pub streams: Vec<StreamDef>,
    pub queries: Vec<QueryDef>,
    pub decisions: Vec<DecisionDef>,
    pub sagas: Vec<SagaDef>,
    pub operations: Vec<OperationDef>,
    pub rewrites: Vec<RewriteDef>,
    pub compactions: Vec<CompactionDef>,
    /// `build()`: what one run's handlers hold, made afresh for each run of
    /// the model and given to its policies', projections', queries', sagas'
    /// and compactions' callbacks.
    pub build: Option<Function>,
    /// `release(built)`: called once a run ends with what `build` made for it.
    pub release: Option<Function>,
    /// Each command's aggregate, by the command's name.
    pub commands: HashMap<String, (usize, Name)>,
    /// Every service key named so far, in the order first named: a callback
    /// is given the services provided to it in this order.
    services: RefCell<Vec<Name>>,
}

/// Upstream blocks the Rust port does not have, as a model's keys.
const UNPORTED_BLOCKS: [(&str, &str); 1] = [("apis", "Apis")];

fn present(value: &JsValue) -> bool {
    if value.is_undefined() || value.is_null() {
        return false;
    }
    if js_sys::Array::is_array(value) {
        return js_sys::Array::from(value).length() > 0;
    }
    true
}

fn unique(names: &[Name], kind: &str) -> Result<(), JsValue> {
    for (at, name) in names.iter().enumerate() {
        if names[..at].contains(name) {
            return Err(invalid(format!("two {kind} are named {name}")));
        }
    }
    Ok(())
}

impl ModelDef {
    /// Read a model's definition. See the README for its shape. Each kind of
    /// block is read and checked in turn, in the order of this function.
    pub fn read(def: &JsValue) -> Result<ModelDef, JsValue> {
        let name = js::string(&get(def, "name"), "the model's name")?;
        for (key, feature) in UNPORTED_BLOCKS {
            if present(&get(def, key)) {
                return Err(not_ported(format!(
                    "{feature} (the model {name} declares {key})"
                )));
            }
        }
        let Aggregates {
            aggregates,
            commands,
        } = read_aggregates(def)?;
        let view_defs = js::list(&get(def, "views"), "views")?;
        let sources = Sources {
            aggregates: aggregates.iter().map(|a| a.name.clone()).collect(),
            views: view_defs
                .iter()
                .map(|v| js::string(&get(v, "name"), "a view's name"))
                .collect::<Result<_, _>>()?,
        };
        let views = read_views(&view_defs, &sources)?;
        let policies = read_policies(def, &sources)?;
        let streams = read_streams(def)?;
        let projections = read_projections(def, &sources, &streams)?;
        let decisions = read_decisions(def, &aggregates, &commands)?;
        let queries = read_queries(def)?;
        let sagas = read_sagas(def)?;
        let operations = read_operations(def)?;
        let rewrites = read_rewrites(def, &sources)?;
        let compactions = read_compactions(def, &sources)?;
        let build = js::optional_function(&get(def, "build"), "build")?;
        let release = js::optional_function(&get(def, "release"), "release")?;
        if release.is_some() && build.is_none() {
            return Err(invalid(
                "the model has release but no build: release is given what build made",
            ));
        }
        Ok(ModelDef {
            name,
            aggregates,
            views,
            policies,
            projections,
            streams,
            queries,
            decisions,
            sagas,
            operations,
            rewrites,
            compactions,
            build,
            release,
            commands,
            services: RefCell::new(Vec::new()),
        })
    }

    /// That the model has no block of a kind under a name.
    pub fn missing(&self, kind: &str, name: &str) -> JsValue {
        invalid(format!("the model {} has no {kind} {name}", self.name))
    }

    pub fn aggregate(&self, name: &str) -> Result<usize, JsValue> {
        self.aggregates
            .iter()
            .position(|a| a.name == name)
            .ok_or_else(|| self.missing("aggregate", name))
    }

    /// A source's name: its aggregate's or its view's.
    pub fn source_name(&self, source: SourceDef) -> &Name {
        match source {
            SourceDef::Aggregate(a) => &self.aggregates[a].name,
            SourceDef::View(v) => &self.views[v].name,
        }
    }

    /// Where a source's events come from, as the runtime names it.
    pub fn origin(&self, source: SourceDef) -> Origin {
        match source {
            SourceDef::Aggregate(a) => Origin::Aggregate(self.aggregates[a].name.clone()),
            SourceDef::View(v) => Origin::View(self.views[v].name.clone()),
        }
    }

    pub fn view(&self, name: &str) -> Result<usize, JsValue> {
        self.views
            .iter()
            .position(|v| v.name == name)
            .ok_or_else(|| self.missing("view", name))
    }

    pub fn query(&self, name: &str) -> Result<usize, JsValue> {
        self.queries
            .iter()
            .position(|q| q.name == name)
            .ok_or_else(|| self.missing("query", name))
    }

    pub fn stream(&self, name: &str) -> Result<usize, JsValue> {
        self.streams
            .iter()
            .position(|s| s.name == name)
            .ok_or_else(|| self.missing("stream", name))
    }

    pub fn rewrite(&self, name: &str) -> Result<usize, JsValue> {
        self.rewrites
            .iter()
            .position(|r| r.name == name)
            .ok_or_else(|| self.missing("rewrite", name))
    }

    pub fn compaction(&self, name: &str) -> Result<usize, JsValue> {
        self.compactions
            .iter()
            .position(|c| c.name == name)
            .ok_or_else(|| self.missing("compaction", name))
    }

    pub fn saga(&self, name: &str) -> Result<usize, JsValue> {
        self.sagas
            .iter()
            .position(|s| s.name == name)
            .ok_or_else(|| self.missing("saga", name))
    }

    /// A service, by its key: named, as the services a callback is given
    /// are, in the order first named.
    pub fn service(&self, key: &str) -> Name {
        let mut services = self.services.borrow_mut();
        if let Some(known) = services.iter().find(|known| *known == key) {
            return known.clone();
        }
        let name = Name::new(key);
        services.push(name.clone());
        name
    }

    /// Every service key named so far, in the order first named.
    pub fn services(&self) -> Vec<Name> {
        self.services.borrow().clone()
    }
}

/// The model's aggregates and views by name: what its blocks name as their sources.
struct Sources {
    aggregates: Vec<Name>,
    views: Vec<String>,
}

impl Sources {
    fn aggregate_at(&self, name: &str) -> Option<usize> {
        self.aggregates.iter().position(|known| *known == name)
    }

    /// The aggregate or the view of this name.
    fn at(&self, name: &str) -> Option<SourceDef> {
        self.aggregate_at(name)
            .map(SourceDef::Aggregate)
            .or_else(|| {
                self.views
                    .iter()
                    .position(|known| known == name)
                    .map(SourceDef::View)
            })
    }

    /// A block's sources: one name, or a list of them.
    fn list(&self, value: &JsValue, what: &str, block: &str) -> Result<Vec<SourceDef>, JsValue> {
        let names = if let Some(name) = value.as_string() {
            vec![name]
        } else {
            js::strings(value, what)?
        };
        names
            .iter()
            .map(|source| {
                self.at(source).ok_or_else(|| {
                    invalid(format!(
                        "{block} {source}, which is not an aggregate or a view of the model"
                    ))
                })
            })
            .collect()
    }

    /// The aggregate a rewrite or a compaction is of.
    fn aggregate(&self, value: &JsValue, what: &str) -> Result<usize, JsValue> {
        let aggregate = js::string(value, what)?;
        self.aggregate_at(&aggregate).ok_or_else(|| {
            invalid(format!(
                "{what} is {aggregate}, which is not an aggregate of the model"
            ))
        })
    }
}

/// The event tags a block takes (`on`); all of them when `None`.
fn tags(value: &JsValue, what: &str) -> Result<Option<Vec<String>>, JsValue> {
    if value.is_undefined() {
        Ok(None)
    } else {
        js::strings(value, what).map(Some)
    }
}

/// A model, defined from JavaScript: the definition and the Rust model built on it.
pub struct Defined {
    pub def: Rc<ModelDef>,
    pub model: alchemy_domain_test::model::Model,
}

impl Defined {
    pub fn new(def: &JsValue) -> Result<Defined, JsValue> {
        let def = Rc::new(ModelDef::read(def)?);
        let model = spec::model(&def).build().map_err(invalid)?;
        Ok(Defined { def, model })
    }
}
