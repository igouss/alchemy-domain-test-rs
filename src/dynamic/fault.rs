//! A host's callback that failed.

use crate::message::Defect;
use std::any::Any;
use std::fmt;
use std::rc::Rc;

/// A callback of the host a dynamic model runs on failed (a JavaScript
/// `keyOf` threw, say): not a defect of the model, which a story reports,
/// but a failure of the host, which ends the run. The runtime goes on with a
/// neutral answer (no events, the state unchanged, no keys) until the next
/// point where it can stop, then the run ends with the first fault.
///
/// Typed code never faults: its callbacks are Rust functions.
#[derive(Clone)]
pub struct Fault {
    message: String,
    payload: Option<Rc<dyn Any>>,
}

impl Fault {
    /// A fault, said in words.
    pub fn new(message: impl Into<String>) -> Fault {
        Fault {
            message: message.into(),
            payload: None,
        }
    }

    /// The same fault, carrying what the host failed with (its error value),
    /// for the host to have back when the run ends.
    #[must_use]
    pub fn with_payload(mut self, payload: Rc<dyn Any>) -> Fault {
        self.payload = Some(payload);
        self
    }

    /// What failed, in words.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// What the host failed with, if it said.
    #[must_use]
    pub fn payload(&self) -> Option<&Rc<dyn Any>> {
        self.payload.as_ref()
    }

    /// How it reads where it halts a run: `a host callback failed: decide threw`.
    pub(crate) fn halting(&self) -> Halting<'_> {
        Halting(self)
    }

    /// The defect of the step or task it halted, which says so.
    pub(crate) fn defect(&self) -> Defect {
        Defect::new(self.halting().to_string())
    }
}

/// A fault, as it reads where it halts a run: see [`Fault::halting`].
pub(crate) struct Halting<'a>(&'a Fault);

impl fmt::Display for Halting<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a host callback failed: {}", self.0)
    }
}

impl fmt::Debug for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fault")
            .field("message", &self.message)
            .field("payload", &self.payload.is_some())
            .finish()
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Fault {}
