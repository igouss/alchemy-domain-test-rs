//! A host's clock and its control (upstream's `Control`, Platform.ts).

use crate::Defect;
use crate::Timestamp;
use crate::block::{Name, StreamRef};
use crate::runtime::{InOrder, Unsettled, drive};
use std::cell::Cell;
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use super::{Failure, Host, HostError};

/// A saga run that died (upstream's `Control.deaths`).
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SagaDeath {
    /// The saga the run is of.
    pub saga: Name,
    /// The key the run was started under.
    pub key: String,
    /// What the run died of.
    pub defect: Defect,
}

/// One event committed (upstream's `Control.commits`).
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Committed {
    /// The stream of the instance the event was committed on: `Account/a-1`.
    pub stream: StreamRef,
    /// The event's number on its stream, from 1.
    pub seq: u64,
}

/// Resets [`Host::driving`] when a poll exits, including on panic unwind.
struct DriveGuard<'a>(&'a Cell<bool>);

impl Drop for DriveGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl Host {
    /// The time on its clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.rt.now()
    }

    /// Set the clock. Nothing falls due until the host settles.
    ///
    /// # Errors
    /// `at` is earlier than now: the clock only moves forward.
    pub fn set_clock(&self, at: Timestamp) -> Result<(), HostError> {
        let now = self.rt.now();
        if at < now {
            return Err(HostError::ClockMovedBack { now, at });
        }
        self.rt.state_mut().set_clock(&self.rt, at);
        Ok(())
    }

    /// Move the clock forward. Nothing falls due until the host settles.
    pub fn advance(&self, by: Duration) {
        self.rt.state_mut().advance(&self.rt, by);
    }

    /// When the next thing falls due: the earliest scheduled command, a
    /// saga's sleep, or a wait's timeout. `None`: nothing waits on the clock.
    #[must_use]
    pub fn next_wake(&self) -> Option<Timestamp> {
        self.rt.state().next_due()
    }

    /// Run the model until it is idle (upstream's `drain`): fire what is
    /// due on the clock, then run every ready unit (a policy's reaction, a
    /// saga's step, a scheduled command) in the order it was queued, and
    /// await the adapters' real calls, until nothing is left to run but
    /// what waits on the clock, a signal or a call. What fails on the way
    /// is kept, not returned: see [`failures`](Self::failures) and
    /// [`deaths`](Self::deaths). Await it on any executor.
    ///
    /// # Errors
    /// A host callback's fault halted the host; the model kept running
    /// (a policy or a saga loops); or it was asked for from inside itself
    /// (an adapter's call settling the host).
    pub async fn settle(&self) -> Result<(), HostError> {
        struct WakeGuard<'a>(&'a Host);
        impl Drop for WakeGuard<'_> {
            fn drop(&mut self) {
                self.0.wake();
            }
        }
        let _wake = WakeGuard(self);
        let mut scheduler = InOrder;
        poll_fn(|cx| {
            if self.driving.replace(true) {
                return Poll::Ready(Err(HostError::Reentered));
            }
            let _guard = DriveGuard(&self.driving);
            let out = drive(&self.rt, &mut scheduler, cx).map_err(Unsettled::host);
            self.wake();
            out
        })
        .await
    }

    /// Settle the host ([`settle`](Self::settle)) and then verify that no new
    /// background failure or saga death occurred and every aggregate invariant,
    /// recorded transition, model invariant, and relation holds
    /// ([`check_rules`](Self::check_rules)).
    ///
    /// # Errors
    /// Any error from [`settle`](Self::settle) or [`check_rules`](Self::check_rules).
    pub async fn settle_strict(&self) -> Result<(), HostError> {
        self.settle().await?;
        self.check_rules()
    }

    /// Check that no new background failure or saga death occurred since the
    /// last check, no transition rule broke (when built with
    /// [`HostBuilder::enforce_invariants`](super::HostBuilder::enforce_invariants)),
    /// the host is settled, and every live aggregate invariant, model invariant,
    /// and relation holds.
    ///
    /// # Errors
    /// The host is halted, new failures or saga deaths were recorded, work is
    /// still ready to run, or a model or aggregate rule does not hold.
    pub fn check_rules(&self) -> Result<(), HostError> {
        self.halted()?;
        let (prev_failures, prev_deaths) = (self.checked_failures.get(), self.checked_deaths.get());
        let (cur_failures, cur_deaths) = self.failure_and_death_counts();
        self.checked_failures.set(cur_failures);
        self.checked_deaths.set(cur_deaths);
        if let Some(defect) = self.first_new_fault(prev_failures, prev_deaths) {
            return Err(HostError::Defect(defect));
        }
        let recorded = {
            let mut inner = self.rt.state_mut();
            let first = inner.violations.first().cloned();
            inner.violations.clear();
            first
        };
        if let Some(violation) = recorded {
            let kind = self
                .model()
                .written()
                .find_map(|(id, kind, _)| (*id == violation.rule).then_some(kind));
            let title = match kind {
                Some(kind) => format!("{} ({kind})", violation.rule),
                None => violation.rule.to_string(),
            };
            return Err(HostError::Defect(Defect::new(format!(
                "{title} is broken: {}",
                violation.detail
            ))));
        }
        let now = self.rt.now();
        let inner = self.rt.state();
        if !inner.quiet() || inner.next_due().is_some_and(|due| due <= now) {
            return Err(HostError::Defect(Defect::new(
                "cannot check rules while work is ready to run: settle the host first",
            )));
        }
        let model = self.model();
        for stream in &inner.streams {
            let spec = &model.aggregates[stream.aggregate];
            for rule in &spec.invariants {
                match (rule.holds)(&stream.state) {
                    Ok(true) => {}
                    Ok(false) => {
                        return Err(HostError::Defect(Defect::new(format!(
                            "{} (invariant) is broken: {} is {}",
                            rule.id,
                            stream.stream,
                            stream.state.code()
                        ))));
                    }
                    Err(fault) => {
                        drop(inner);
                        self.rt.fault(fault.clone());
                        return Err(HostError::Faulted(fault));
                    }
                }
            }
        }
        for kind in [crate::verify::RuleKind::ModelInvariant, crate::verify::RuleKind::Relation] {
            for rule in model.rules(kind) {
                match rule.holds_in(model, &inner, now) {
                    Ok(true) => {}
                    Ok(false) => {
                        return Err(HostError::Defect(Defect::new(format!(
                            "{} ({kind}) is broken: {}",
                            rule.id,
                            rule.unheld()
                        ))));
                    }
                    Err(misread) => {
                        return Err(HostError::Defect(Defect::new(misread.to_string())));
                    }
                }
            }
        }
        Ok(())
    }

    /// Current counts of recorded failures and saga deaths, in a single borrow.
    pub(crate) fn failure_and_death_counts(&self) -> (usize, usize) {
        let inner = self.rt.state();
        (inner.failures.len(), inner.deaths.len())
    }

    /// The first failure or saga death recorded after the given counts, if any.
    pub(crate) fn first_new_fault(&self, failures: usize, deaths: usize) -> Option<Defect> {
        let inner = self.rt.state();
        if let Some(failure) = inner.failures.get(failures) {
            return Some(Defect::new(format!("what it set off failed: {failure}")));
        }
        if let Some(death) = inner.deaths.get(deaths) {
            return Some(Defect::new(format!(
                "what it set off failed: saga {} run {} died with {}",
                death.run.saga, death.run.key, death.defect
            )));
        }
        None
    }

    /// Every failure of the run so far, oldest first: a policy's reaction,
    /// a scheduled command or a projection's handler that died, a view or a
    /// projection that broke its declaration, or a compaction due after a
    /// commit that failed.
    #[must_use]
    pub fn failures(&self) -> Vec<Failure> {
        let inner = self.rt.state();
        inner.failures.iter().cloned().map(Failure).collect()
    }

    /// Every saga run that died so far, oldest first.
    #[must_use]
    pub fn deaths(&self) -> Vec<SagaDeath> {
        let inner = self.rt.state();
        (inner.deaths.iter())
            .map(|death| SagaDeath {
                saga: death.run.saga.clone(),
                key: death.run.key.to_string(),
                defect: death.defect.clone(),
            })
            .collect()
    }

    /// Every event committed so far, in the order they were.
    #[must_use]
    pub fn commits(&self) -> Vec<Committed> {
        let inner = self.rt.state();
        (inner.commits.iter())
            .map(|&(place, seq)| Committed { stream: inner.streams[place].source.clone(), seq })
            .collect()
    }
}
