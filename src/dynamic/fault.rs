//! A host's callback that failed.

use crate::Defect;
use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// What a host's run, or a story's, halted with: not a defect of the model, which a story reports,
/// but a failure of what the model runs on. A callback of the JavaScript binding threw, say, or a
/// host's caller asked a query without the request context it declares. The runtime goes on with
/// a neutral answer (no events, the state unchanged, no keys) until the next point where it can
/// stop, then the run ends with the first fault: each `Faulted` variant of [`host`](crate::host)'s
/// errors holds it. It reads as what failed (`decide threw`).
/// See [the host module's example](crate::host#examples).
#[derive(Clone)]
pub struct Fault {
    message: String,
    pub(super) payload: Option<Arc<dyn Any + Send + Sync>>,
}

impl Fault {
    pub(crate) fn new(message: impl Into<String>) -> Fault {
        Fault { message: message.into(), payload: None }
    }

    /// What failed, in words: what it reads as.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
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
