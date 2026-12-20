//! What one run of a model holds besides its events: the stores its
//! projections write and its queries read, and anything else its handlers
//! share. A model holds factories, not handlers: each run (each order a story
//! explores, each sequence `Verify` runs) builds its handlers afresh over one
//! new `Resources`, as upstream builds a story's Layer per order (Story.ts).

#[cfg(feature = "wasm")]
mod binding;

use crate::dynamic::Fault;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

/// What a run does when it ends, to release what its handlers hold.
type Release = Box<dyn FnOnce() -> Result<(), Fault>>;

/// The values one run's handlers share, one per type: a projection and the
/// queries that read its store take the same `Rc<LedgerStore>` from it.
/// See [the module's example](crate::model#examples).
#[derive(Default)]
pub struct Resources {
    values: HashMap<TypeId, Rc<dyn Any>>,
    /// Run when the run ends, latest first.
    releases: Vec<Release>,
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
        match self.values.entry(TypeId::of::<T>()) {
            Entry::Occupied(entry) => {
                if let Ok(value) = Rc::clone(entry.get()).downcast::<T>() {
                    return value;
                }
                let value = Rc::new(make());
                *entry.into_mut() = value.clone();
                value
            }
            Entry::Vacant(entry) => {
                let value = Rc::new(make());
                entry.insert(value.clone());
                value
            }
        }
    }

    /// The run's `T`, if a handler asked for one.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<Rc<T>> {
        self.values.get(&TypeId::of::<T>())?.clone().downcast().ok()
    }

    pub(crate) fn release(&mut self) -> Result<(), Fault> {
        let releases = std::mem::take(&mut self.releases);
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
