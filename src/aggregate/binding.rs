//! What only the JavaScript binding asks of a command's context: a service by its name.

use crate::Cx;
use crate::block::Name;
use crate::context::Context;
use crate::dynamic::Key;
use std::any::Any;

impl<'a, X: Context> Cx<'a, X> {
    /// The service provided under `name`, whatever its type: how a host
    /// whose services are named at run time reads one.
    #[must_use]
    pub(crate) fn named(&self, name: &Name) -> Option<&'a dyn Any> {
        self.services.service(&Key::named(name.clone()))
    }
}
