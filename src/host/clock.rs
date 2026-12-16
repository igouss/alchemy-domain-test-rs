//! A host's clock and its control (upstream's `Control`, Platform.ts).

use crate::Defect;
use crate::Timestamp;
use crate::block::{Name, StreamRef};
use crate::runtime::{InOrder, Moment, Unsettled, drive};
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use super::{Failure, Host, HostError};

/// A saga run that died (upstream's `Control.deaths`).
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq)]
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

impl Host {
    /// The time on its clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.rt.now().into()
    }

    /// Set the clock. Nothing falls due until the host settles.
    ///
    /// # Errors
    /// `at` is earlier than now: the clock only moves forward.
    pub fn set_clock(&self, at: Timestamp) -> Result<(), HostError> {
        let moved = Moment::of(at);
        let mut inner = self.rt.state_mut();
        if moved < inner.now {
            let now = inner.now.into();
            return Err(HostError::ClockMovedBack { now, at });
        }
        inner.set_clock(&self.rt.setup, moved);
        Ok(())
    }

    /// Move the clock forward. Nothing falls due until the host settles.
    pub fn advance(&self, by: Duration) {
        self.rt.state_mut().advance(&self.rt.setup, by);
    }

    /// When the next thing falls due: the earliest scheduled command, a
    /// saga's sleep, or a wait's timeout. `None`: nothing waits on the clock.
    #[must_use]
    pub fn next_wake(&self) -> Option<Timestamp> {
        self.rt.state().next_due().map(Timestamp::from)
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
        let mut scheduler = InOrder;
        let settled = poll_fn(|cx| {
            if self.driving.replace(true) {
                return Poll::Ready(Err(HostError::Reentered));
            }
            let polled = drive(&self.rt, &mut scheduler, cx);
            self.driving.set(false);
            polled.map_err(Unsettled::host)
        })
        .await;
        self.wake();
        settled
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
