use crate::dynamic::Key;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;

/// The services provided to commands, each by its key: a typed one by its type.
/// See [the driver module's example](crate::driver#examples), whose app is given them.
#[derive(Debug, Clone, Default)]
pub struct Services(pub(super) Rc<HashMap<Key, Rc<dyn Any>>>);

impl Services {
    /// The service of type `T`, if one was provided.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.service(&Key::service::<T>()).and_then(|value| value.downcast_ref::<T>())
    }

    #[must_use]
    pub(crate) fn service(&self, key: &Key) -> Option<&dyn Any> {
        self.0.get(key).map(|value| &**value)
    }

    pub(crate) fn only(&self, keep: impl Fn(&Key) -> bool) -> Services {
        let mut filtered: Option<HashMap<Key, Rc<dyn Any>>> = None;
        for (i, (key, value)) in self.0.iter().enumerate() {
            if keep(key) {
                if let Some(map) = &mut filtered {
                    map.insert(key.clone(), value.clone());
                }
            } else if filtered.is_none() {
                let mut map = HashMap::with_capacity(self.0.len().saturating_sub(1));
                for (k, v) in self.0.iter().take(i) {
                    map.insert(k.clone(), v.clone());
                }
                filtered = Some(map);
            }
        }
        match filtered {
            Some(map) => Services(Rc::new(map)),
            None => self.clone(),
        }
    }

    /// These services, with one more (replacing an earlier one of its type).
    #[must_use]
    pub fn with<T: 'static>(self, value: T) -> Self {
        self.with_shared(Rc::new(value))
    }

    /// The same, for a value shared with whoever else holds it.
    #[must_use]
    pub fn with_shared<T: 'static>(mut self, value: Rc<T>) -> Self {
        self.insert(Key::service::<T>(), value);
        self
    }

    #[must_use]
    pub(crate) fn overlaid(mut self, over: &Services) -> Self {
        if over.0.is_empty() {
            return self;
        }
        let map = Rc::make_mut(&mut self.0);
        for (key, value) in over.0.iter() {
            map.insert(key.clone(), value.clone());
        }
        self
    }

    pub(crate) fn insert(&mut self, key: Key, value: Rc<dyn Any>) {
        Rc::make_mut(&mut self.0).insert(key, value);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&Key, &Rc<dyn Any>)> {
        self.0.iter()
    }

    pub(crate) fn from_map(map: HashMap<Key, Rc<dyn Any>>) -> Services {
        Services(Rc::new(map))
    }
}
