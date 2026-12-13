//! What only the JavaScript binding asks of a query's context: a service by its name.

use super::Ask;
use crate::block::Name;
use crate::context::Context;
use crate::dynamic::Key;
use std::any::Any;

impl<X: Context> Ask<'_, X> {
    /// The service provided under `name`, whatever its type: how a host
    /// whose services are named at run time reads one.
    #[must_use]
    pub(crate) fn named(&self, name: &Name) -> Option<&dyn Any> {
        self.services.service(&Key::named(name.clone()))
    }
}
