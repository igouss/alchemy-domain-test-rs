//! What only the JavaScript binding asks of a model: a block's states by its name at one moment,
//! and a service provided by its name.

use super::{Services, World};
use crate::block::Name;
use crate::dynamic::{Key, Val};
use std::any::Any;
use std::rc::Rc;

impl<'a> World<'a> {
    /// Every instance of the aggregate `aggregate` that recorded something,
    /// in the order each first did, with its state: for a model defined at
    /// run time, whose aggregates have no Rust type.
    pub(crate) fn aggregate_states(
        &self,
        aggregate: &str,
    ) -> impl Iterator<Item = (&'a str, &'a Val)> + 'a {
        let at = self.held(self.model.aggregate_of(&Key::named(aggregate.to_string())));
        self.inner
            .streams
            .iter()
            .filter(move |instance| Some(instance.aggregate) == at)
            .map(|instance| (instance.id(), &instance.state))
    }

    /// Every key of the view `view` that an event reached, in key order,
    /// with its state: for a model defined at run time.
    pub(crate) fn view_states(&self, view: &str) -> impl Iterator<Item = (&'a str, &'a Val)> + 'a {
        let held = self.held(self.model.view_of(&Key::named(view.to_string()))).is_some();
        let view = view.to_string();
        self.inner
            .views
            .iter()
            .filter(move |((name, _), _)| held && **name == *view)
            .map(|((_, key), state)| (key.as_str(), state))
    }
}

impl Services {
    /// How a host whose services are named at run time provides one, replacing an earlier one
    /// under `name`.
    #[must_use]
    pub(crate) fn with_named(mut self, name: Name, value: Rc<dyn Any>) -> Self {
        self.insert(Key::named(name), value);
        self
    }

    pub(crate) fn remove(&mut self, key: &Key) {
        Rc::make_mut(&mut self.0).remove(key);
    }
}
