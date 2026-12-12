//! The values a verification sends each act's request contexts with: each
//! act whose command declares a context is tried with each value given of
//! it, as upstream's middleware lets in whoever its request context allows.

use crate::context::ContextKey;
use crate::dynamic::{Name, ServiceKey};
use crate::message::short_type_name;
use crate::model::Services;
use crate::story::Step;
use std::any::Any;
use std::fmt::Debug;
use std::rc::Rc;

use super::search::Picker;
use super::trace::Did;

/// Each value given of each request context, by its type.
#[derive(Default)]
pub(super) struct Contexts(Vec<Candidates>);

/// The values one request context is tried with.
struct Candidates {
    key: ServiceKey,
    name: &'static str,
    /// Each value, and how a story provides it.
    values: Vec<(Rc<dyn Any>, Rc<dyn Debug>)>,
}

/// A value given: of the context at the first place, the value at the second.
pub(super) type Pick = (usize, usize);

/// A command given, by its name, and the request contexts it declares.
pub(super) type Declared<'a> = (&'a Name, &'a [ContextKey]);

impl Contexts {
    /// One more value to try a context of type `T` with.
    pub(super) fn add<T: Debug + 'static>(&mut self, value: T) {
        let key = ServiceKey::of::<T>();
        let value = Rc::new(value);
        let value: (Rc<dyn Any>, Rc<dyn Debug>) = (value.clone(), value);
        if let Some(candidates) = self.0.iter_mut().find(|candidates| candidates.key == key) {
            candidates.values.push(value);
        } else {
            self.0.push(Candidates { key, name: short_type_name::<T>(), values: vec![value] });
        }
    }

    /// Each request context a command given declares that no value is given of.
    pub(super) fn unprovided(&self, commands: &[Declared<'_>]) -> Vec<String> {
        let mut unprovided: Vec<String> = Vec::new();
        for (command, declared) in commands {
            for context in declared.iter().filter(|context| self.at(context).is_none()) {
                let why = format!(
                    "{command} needs the request context {}: give Verify a value of it with .provide(..)",
                    context.name
                );
                if !unprovided.contains(&why) {
                    unprovided.push(why);
                }
            }
        }
        unprovided
    }

    /// Each context given that no command given declares.
    pub(super) fn undeclared(&self, commands: &[Declared<'_>]) -> Vec<String> {
        let declared = |candidates: &Candidates| {
            (commands.iter().flat_map(|(_, declared)| declared.iter()))
                .any(|context| context.key == candidates.key)
        };
        (self.0.iter().filter(|candidates| !declared(candidates)))
            .map(|candidates| {
                format!(
                    "Verify provides {}, and no command given declares it as its request context",
                    candidates.name
                )
            })
            .collect()
    }

    /// Each context given more than once that no command given declares:
    /// a driver's verification tries only a declared context with each value.
    pub(super) fn repeated(&self, commands: &[Declared<'_>]) -> Vec<String> {
        let declared = |candidates: &Candidates| {
            (commands.iter().flat_map(|(_, declared)| declared.iter()))
                .any(|context| context.key == candidates.key)
        };
        (self.0.iter().filter(|candidates| candidates.values.len() > 1 && !declared(candidates)))
            .map(|candidates| {
                format!(
                    "Verify provides {} more than once, and no command given declares it as its request context",
                    candidates.name
                )
            })
            .collect()
    }

    fn at(&self, context: &ContextKey) -> Option<usize> {
        self.0.iter().position(|candidates| candidates.key == context.key)
    }

    /// The services a command that declares `declared` is sent with: a value
    /// of each, picked among those given. Each picked that is not the value
    /// the story already provides is a `provide` before it.
    pub(super) fn pick(
        &self,
        declared: &[ContextKey],
        provided: &mut Vec<Pick>,
        picks: &mut dyn Picker,
        trace: &mut Vec<Did>,
    ) -> Services {
        let mut services = Services::default();
        for at in declared.iter().filter_map(|context| self.at(context)) {
            let candidates = &self.0[at];
            let value = match candidates.values.len() {
                1 => 0,
                among => picks.pick(among),
            };
            services.insert(candidates.key.clone(), candidates.values[value].0.clone());
            if provide(provided, (at, value)) {
                trace.push(Did::Provided(format!("{:?}", candidates.values[value].1)));
            }
        }
        services
    }

    /// Every way to send a command that declares `declared`: one value of
    /// each, picked among those given.
    pub(super) fn ways(&self, declared: &[ContextKey]) -> Vec<Vec<Pick>> {
        let mut ways = vec![Vec::new()];
        for at in declared.iter().filter_map(|context| self.at(context)) {
            ways = (ways.iter())
                .flat_map(|way: &Vec<Pick>| {
                    (0..self.0[at].values.len())
                        .map(move |value| [way.clone(), vec![(at, value)]].concat())
                })
                .collect();
        }
        ways
    }

    /// The first value given of each context.
    pub(super) fn firsts(&self) -> Vec<Pick> {
        (0..self.0.len()).map(|at| (at, 0)).collect()
    }

    /// Every value given of each context, in order.
    pub(super) fn every(&self) -> Vec<Pick> {
        (self.0.iter().enumerate())
            .flat_map(|(at, candidates)| (0..candidates.values.len()).map(move |value| (at, value)))
            .collect()
    }

    /// The services the values `picked` make: of a context picked twice, the later.
    pub(super) fn services(&self, picked: &[Pick]) -> Services {
        let mut services = Services::default();
        for &(at, value) in picked {
            services.insert(self.0[at].key.clone(), self.0[at].values[value].0.clone());
        }
        services
    }

    /// The step that provides the value `picked`.
    pub(super) fn step(&self, (at, value): Pick) -> Step {
        let candidates = &self.0[at];
        let (value, shown) = candidates.values[value].clone();
        Step::Provide {
            service: Name::of_static(candidates.name),
            key: candidates.key.clone(),
            value,
            shown,
        }
    }
}

/// Provide the value `picked` from now on: whether it was not the one
/// provided last. A typed story carries only what it was provided last, so
/// the story a verification prints provides a value again after one of
/// another context.
pub(super) fn provide(provided: &mut Vec<Pick>, picked: Pick) -> bool {
    if provided.last() == Some(&picked) {
        return false;
    }
    provided.retain(|(at, _)| *at != picked.0);
    provided.push(picked);
    true
}
