use crate::dynamic::{Advance, Key};
use crate::host::HostError;
use crate::model::Services;
use crate::story::{ComputedCarry, Computes, NotProvided, Provider, Sent, StaticCarry, StepFailed};
use crate::time::ClockAt;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;

use super::{Fail, StoryRun};

/// Whether any non-`Provide` step has already run at the current clock time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClockPhase {
    Initial,
    Running,
}

/// Carried request contexts for a single `when` step.
#[derive(Clone, Copy)]
pub(super) enum WhenCarried<'a> {
    Static(&'a Services),
    Computed(&'a Computes<Services>),
}

enum ServiceEntry {
    Static(Rc<dyn Any>),
    Computed(Provider),
}

/// Provided and computed services active at the current point of a story run.
#[derive(Default)]
pub(super) struct ServiceEnv {
    entries: HashMap<Key, ServiceEntry>,
}

impl ServiceEnv {
    pub(super) fn apply_static(&mut self, carry: &StaticCarry) {
        if carry.replace_shown.is_some() {
            self.entries.clear();
        }
        for (key, value) in carry.contexts.iter() {
            self.entries.insert(key.clone(), ServiceEntry::Static(value.clone()));
        }
    }

    pub(super) fn apply_computed(&mut self, carry: &ComputedCarry) {
        match &carry.overlay {
            None => self.entries.clear(),
            Some((key, provider)) => {
                self.entries.insert(key.clone(), ServiceEntry::Computed(provider.clone()));
            }
        }
    }

    pub(super) fn static_services(&self) -> Services {
        let mut map = HashMap::new();
        for (key, entry) in &self.entries {
            match entry {
                ServiceEntry::Static(value) => {
                    map.insert(key.clone(), value.clone());
                }
                ServiceEntry::Computed(_) => {}
            }
        }
        Services::from_map(map)
    }

    pub(super) fn static_with(&self, carried: Option<&Services>) -> Services {
        let base = self.static_services();
        match carried {
            Some(carried) => base.overlaid(carried),
            None => base,
        }
    }

    pub(super) fn resolve_for(
        &self,
        sent: &Sent<'_>,
        carried: Option<WhenCarried<'_>>,
    ) -> Result<Services, NotProvided> {
        let mut map = HashMap::with_capacity(self.entries.len());
        for (key, entry) in &self.entries {
            let value = match entry {
                ServiceEntry::Static(value) => value.clone(),
                ServiceEntry::Computed(provider) => provider(sent)?,
            };
            map.insert(key.clone(), value);
        }
        let services = Services::from_map(map);
        match carried {
            None => Ok(services),
            Some(WhenCarried::Static(extra)) => Ok(services.overlaid(extra)),
            Some(WhenCarried::Computed(make)) => Ok(services.overlaid(&make(sent)?)),
        }
    }
}

impl StoryRun<'_, '_> {
    pub(super) async fn clock(&mut self, at: &ClockAt, fail: impl Fail) -> Result<(), StepFailed> {
        let at = at.time().map_err(|not_a_time| fail(not_a_time.to_string()))?;
        // Once a step has run at the current time, the clock only moves forward.
        let now = self.rt.now();
        if self.clock_phase == ClockPhase::Running && at < now {
            let moved_back: HostError = HostError::ClockMovedBack { now, at };
            return Err(fail(moved_back.to_string())
                .compared(format!("{} or later", now.to_iso()), at.to_iso()));
        }
        self.rt.state_mut().set_clock(self.rt, at);
        self.settle().await
    }

    pub(super) async fn advance(
        &mut self,
        by: &Advance,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let by = by.forward().map_err(|not_forward| fail(not_forward.to_string()))?;
        self.rt.state_mut().advance(self.rt, by);
        self.settle().await
    }

    pub(super) async fn shred(&mut self, subject: &str, reuse: bool) -> Result<(), StepFailed> {
        if reuse {
            self.rt.state_mut().vault.shred_for_reuse(subject);
        } else {
            self.rt.state_mut().vault.shred(subject);
        }
        self.settle().await
    }
}
