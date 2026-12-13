//! A story by name, run on this thread, as the tests of the binding run one.

use crate::driver::Driver;
use crate::runtime::block_on;
use crate::story::{DynStory, Halt};

impl DynStory {
    /// Run the story on a driver on this thread.
    pub(crate) fn outcome_on<D: Driver>(&self, driver: &D) -> Result<(), Halt> {
        block_on(self.run_on(driver))
    }

    /// Run the story on a driver on this thread, and panic with the report if it fails.
    #[track_caller]
    pub(crate) fn check_on<D: Driver>(&self, driver: &D) {
        if let Err(halt) = self.outcome_on(driver) {
            panic!("\n{halt}\n");
        }
    }
}
