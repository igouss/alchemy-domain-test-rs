//! What one run of a model holds besides its events: the stores its
//! projections write and its queries read, and anything else its handlers
//! share. A model holds factories, not handlers: each run (each order a story
//! explores, each sequence `Verify` runs) builds its handlers afresh over one
//! new `Resources`, as upstream builds a story's Layer per order (Story.ts).

use crate::dynamic::Fault;
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What a run does when it ends, to release what its handlers hold.
type Release = Box<dyn FnOnce() -> Result<(), Fault>>;

/// The values one run's handlers share, one per type: a projection and the
/// queries that read its store take the same `Rc<LedgerStore>` from it.
#[derive(Default)]
pub struct Resources {
    values: HashMap<TypeId, Rc<dyn Any>>,
    /// Run when the run ends, latest first.
    releases: RefCell<Vec<Release>>,
}

impl std::fmt::Debug for Resources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resources").finish_non_exhaustive()
    }
}

impl Resources {
    /// The run's `T`, made with `Default` when the run first asks for it.
    pub fn shared<T: Default + 'static>(&mut self) -> Rc<T> {
        self.shared_with(T::default)
    }

    /// The run's `T`, made with `make` when the run first asks for it.
    pub fn shared_with<T: 'static>(&mut self, make: impl FnOnce() -> T) -> Rc<T> {
        let value = self
            .values
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Rc::new(make()))
            .clone();
        // Only `shared_with::<T>` writes under `T`'s type, and it writes a `T`.
        value
            .downcast()
            .unwrap_or_else(|_| unreachable!("the value under a type is of that type"))
    }

    /// The run's `T`, if a handler asked for one.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<Rc<T>> {
        let value = self.values.get(&TypeId::of::<T>())?.clone();
        Some(
            value
                .downcast()
                .unwrap_or_else(|_| unreachable!("the value under a type is of that type")),
        )
    }

    /// Release something when the run ends (a host's per-run state, say),
    /// after its last step and before its outcome is read: a fault halts the
    /// run, as a host callback's does. Releases run latest first. A run that
    /// never ends (a `Verify` sequence, a story that stops exploring, a
    /// panic) releases when it is dropped, where a fault has no run to halt.
    pub fn on_release(&mut self, release: impl FnOnce() -> Result<(), Fault> + 'static) {
        self.releases.get_mut().push(Box::new(release));
    }

    /// Run every release: the first fault, if any.
    pub(crate) fn release(&self) -> Result<(), Fault> {
        let releases = std::mem::take(&mut *self.releases.borrow_mut());
        let mut first = Ok(());
        for release in releases.into_iter().rev() {
            if let Err(fault) = release()
                && first.is_ok()
            {
                first = Err(fault);
            }
        }
        first
    }
}

impl Drop for Resources {
    fn drop(&mut self) {
        // A run that ended released already: this is one that was dropped
        // without ending, and has no outcome for a fault to change.
        drop(self.release());
    }
}
