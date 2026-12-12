//! The values a verification sends each act's request contexts with: each
//! act whose command declares a context is tried with each value given of
//! it, as upstream's middleware lets in whoever its request context allows.

use crate::context::ContextKey;
use crate::dynamic::{Key, ServiceKey};
use crate::message::short_type_name;
use crate::model::{ModelDef, Services};
use std::any::Any;
use std::fmt::Debug;
use std::rc::Rc;

use super::Action;
use super::search::Picker;
use super::trace::Did;

/// Each value given of each request context, by its type.
#[derive(Default)]
pub(super) struct Contexts(Vec<Candidates>);

/// The values one request context is tried with.
struct Candidates {
    key: ServiceKey,
    name: &'static str,
    /// Each value, and how its `Debug` shows it: a story provides it so.
    values: Vec<(Rc<dyn Any>, String)>,
}

impl Contexts {
    /// One more value to try a context of type `T` with.
    pub(super) fn add<T: Debug + 'static>(&mut self, value: T) {
        let key = ServiceKey::of::<T>();
        let shown = format!("{value:?}");
        let value: (Rc<dyn Any>, String) = (Rc::new(value), shown);
        if let Some(candidates) = self.0.iter_mut().find(|candidates| candidates.key == key) {
            candidates.values.push(value);
        } else {
            self.0.push(Candidates { key, name: short_type_name::<T>(), values: vec![value] });
        }
    }

    /// Each request context a command among `actions` declares that no
    /// value is given of, and each given that none of them declares.
    pub(super) fn unmatched(&self, model: &ModelDef, actions: &[Action]) -> Vec<String> {
        let mut unmatched: Vec<String> = Vec::new();
        for action in actions {
            let key = &action.sending.key;
            for context in model.context_of(key) {
                let why = format!(
                    "{} needs the request context {}: give Verify a value of it with .provide(..)",
                    key.name, context.name
                );
                if self.of(context).is_none() && !unmatched.contains(&why) {
                    unmatched.push(why);
                }
            }
        }
        let declared = |candidates: &Candidates| {
            (actions.iter().flat_map(|action| model.context_of(&action.sending.key)))
                .any(|context| context.key == candidates.key)
        };
        unmatched.extend(self.0.iter().filter(|candidates| !declared(candidates)).map(
            |candidates| {
                format!(
                    "Verify provides {}, and no command given declares it as its request context",
                    candidates.name
                )
            },
        ));
        unmatched
    }

    fn of(&self, context: &ContextKey) -> Option<&Candidates> {
        self.0.iter().find(|candidates| candidates.key == context.key)
    }

    /// The services the command under `key` is sent with: a value of each
    /// context it declares, picked among those given. Each picked that is
    /// not the value the story already provides is a `provide` before it.
    pub(super) fn pick(
        &self,
        model: &ModelDef,
        key: &Key,
        provided: &mut Vec<(ServiceKey, usize)>,
        picks: &mut dyn Picker,
        trace: &mut Vec<Did>,
    ) -> Services {
        let mut services = Services::default();
        for candidates in model.context_of(key).iter().filter_map(|context| self.of(context)) {
            let at = match candidates.values.len() {
                1 => 0,
                among => picks.pick(among),
            };
            let (value, shown) = &candidates.values[at];
            services.insert(candidates.key.clone(), value.clone());
            match provided.iter_mut().find(|(key, _)| *key == candidates.key) {
                Some((_, was)) if *was == at => continue,
                Some((_, was)) => *was = at,
                None => provided.push((candidates.key.clone(), at)),
            }
            trace.push(Did::Provided(shown.clone()));
        }
        services
    }
}
