//! What a JavaScript callback threw, carried by the fault it is.

use crate::dynamic::Fault;
use std::any::Any;
use std::sync::Arc;

impl Fault {
    /// The same fault, carrying what the host failed with (its error value), for the host to have
    /// back when the run ends.
    #[must_use]
    pub(crate) fn with_payload<T: Any + Send + Sync>(mut self, payload: T) -> Fault {
        self.payload = Some(Arc::new(payload));
        self
    }

    /// What the host failed with, if it said so with a `T`.
    #[must_use]
    pub(crate) fn payload<T: Any>(&self) -> Option<&T> {
        self.payload.as_deref()?.downcast_ref()
    }
}
