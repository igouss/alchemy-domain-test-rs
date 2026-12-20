use crate::block::{Name, StreamRef};
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

#[derive(Debug)]
pub(crate) struct KeyedMap<V>(BTreeMap<Name, BTreeMap<String, V>>);

impl<V> Default for KeyedMap<V> {
    fn default() -> Self {
        KeyedMap(BTreeMap::new())
    }
}

impl<V> KeyedMap<V> {
    pub(crate) fn new() -> Self {
        KeyedMap(BTreeMap::new())
    }

    pub(crate) fn get(&self, name: &str, key: &str) -> Option<&V> {
        self.0.get(name)?.get(key)
    }

    pub(crate) fn with_mut<R>(
        &mut self,
        name: &Name,
        key: &str,
        init: impl FnOnce() -> V,
        f: impl FnOnce(&mut V) -> R,
    ) -> R {
        let by_key = if let Some(by_key) = self.0.get_mut(name) {
            by_key
        } else {
            self.0.entry(name.clone()).or_default()
        };
        if let Some(value) = by_key.get_mut(key) {
            return f(value);
        }
        let value = by_key.entry(key.to_string()).or_insert_with(init);
        f(value)
    }

    pub(crate) fn with_default<R>(
        &mut self,
        name: &Name,
        key: &str,
        f: impl FnOnce(&mut V) -> R,
    ) -> R
    where
        V: Default,
    {
        self.with_mut(name, key, V::default, f)
    }

    pub(crate) fn iter_of<'a>(
        &'a self,
        name: &str,
    ) -> impl Iterator<Item = (&'a str, &'a V)> + use<'a, V> {
        self.0
            .get(name)
            .into_iter()
            .flat_map(|by_key| by_key.iter().map(|(key, value)| (key.as_str(), value)))
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct RunKey {
    pub saga: Name,
    pub key: Rc<str>,
}

impl RunKey {
    pub(crate) fn new(saga: impl Into<Name>, key: impl Into<Rc<str>>) -> RunKey {
        RunKey { saga: saga.into(), key: key.into() }
    }
}

/// `Saga/key`, as a task's label and a run's defect name it.
impl fmt::Display for RunKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.saga, self.key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SignalKey {
    pub run: RunKey,
    pub signal: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ScheduleKey {
    pub stream: StreamRef,
    pub id: Rc<str>,
}
