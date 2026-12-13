//! Installing a backend: what a prover does for the time it runs domain code.

use super::{Backend, CURRENT};
use std::rc::Rc;

/// Install a backend on this thread until the guard is dropped.
#[must_use = "the backend is uninstalled when the guard is dropped"]
pub(crate) fn install(backend: Rc<dyn Backend>) -> Installed {
    let previous = CURRENT.with(|current| current.replace(Some(backend)));
    Installed { previous }
}

/// Puts back the backend that was installed before.
pub(crate) struct Installed {
    previous: Option<Rc<dyn Backend>>,
}

impl std::fmt::Debug for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Installed").finish_non_exhaustive()
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CURRENT.with(|current| *current.borrow_mut() = previous);
    }
}
