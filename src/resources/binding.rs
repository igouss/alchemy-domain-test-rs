//! What only the JavaScript binding asks of a run's resources: a release when the run ends.

use super::Resources;
use crate::dynamic::Fault;

impl Resources {
    /// Release something when the run ends (a host's per-run state, say),
    /// after its last step and before its outcome is read: a fault halts the
    /// run, as a host callback's does. Releases run latest first. A run that
    /// never ends (a `Verify` sequence, a story that stops exploring, a
    /// panic) releases when it is dropped, where a fault has no run to halt.
    pub(crate) fn on_release(&mut self, release: impl FnOnce() -> Result<(), Fault> + 'static) {
        self.releases.get_mut().push(Box::new(release));
    }
}
