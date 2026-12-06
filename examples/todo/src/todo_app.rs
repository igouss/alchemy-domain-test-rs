use crate::todos::TodoStore;
use alchemy_domain_test::prelude::*;

/// The service as one session runs it: its store, and the clock it reads.
#[derive(Debug)]
pub struct TodoApp<T> {
    pub store: T,
    pub now: Timestamp,
}

/// When the service's clock starts: 2026-01-01T00:00:00Z, as a host's does.
pub const START: Timestamp = Timestamp::from_millis(1_767_225_600_000);

impl<T: TodoStore> Default for TodoApp<T> {
    fn default() -> TodoApp<T> {
        TodoApp {
            store: T::default(),
            now: START,
        }
    }
}

impl<T> TodoApp<T> {
    /// Set the clock: it only moves forward.
    ///
    /// # Errors
    /// A time before the clock's.
    pub fn set_clock(&mut self, at: Timestamp) -> Result<(), Defect> {
        if at < self.now {
            return Err(Defect::new(format!(
                "the clock only moves forward, not from {} to {}",
                self.now, at
            )));
        }
        self.now = at;
        Ok(())
    }
}
