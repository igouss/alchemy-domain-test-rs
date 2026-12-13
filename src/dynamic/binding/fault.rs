//! What a JavaScript callback threw, carried by the fault it is.

use crate::dynamic::Fault;
use std::any::Any;
use std::rc::Rc;

impl Fault {
    /// The same fault, carrying what the host failed with (its error value), for the host to have
    /// back when the run ends.
    #[must_use]
    pub(crate) fn with_payload(mut self, payload: Rc<dyn Any>) -> Fault {
        self.payload = Some(payload);
        self
    }

    /// What the host failed with, if it said.
    #[must_use]
    pub(crate) fn payload(&self) -> Option<&Rc<dyn Any>> {
        self.payload.as_ref()
    }
}
