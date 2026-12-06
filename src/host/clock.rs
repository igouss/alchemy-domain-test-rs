//! A host's clock and its control (upstream's `Control`, Platform.ts):
//! the time, what falls due next, settling, and what the run kept of its
//! failures, its sagas' deaths and its commits.

use crate::dynamic::{Name, StreamRef};
use crate::message::Defect;
use crate::runtime::{InOrder, drive};
use crate::time::{Timestamp, millis};
use std::cell::RefCell;
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use super::{ClockMovedBack, Failure, Host, SettleError};

/// A saga run that died (upstream's `Control.deaths`).
#[derive(Clone, Debug, PartialEq)]
pub struct SagaDeath {
    pub saga: Name,
    pub key: String,
    pub defect: Defect,
}

/// One event committed, in the order of the run's commits (upstream's
/// `Control.commits`): its instance's stream, and its number there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    pub stream: StreamRef,
    pub seq: u64,
}

impl Host {
    /// The time on its clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        Timestamp::from_millis(self.shared().borrow().now)
    }

    /// Set the clock. Nothing falls due until the host settles.
    ///
    /// # Errors
    /// `at` is earlier than now: the clock only moves forward.
    pub fn set_clock(&self, at: Timestamp) -> Result<(), ClockMovedBack> {
        let mut inner = self.shared().borrow_mut();
        let now = Timestamp::from_millis(inner.now);
        if at < now {
            return Err(ClockMovedBack { now, at });
        }
        inner.now = at.millis();
        Ok(())
    }

    /// Move the clock forward. Nothing falls due until the host settles.
    pub fn advance(&self, by: Duration) {
        let mut inner = self.shared().borrow_mut();
        inner.now = inner.now.saturating_add(millis(by));
    }

    /// When the next thing falls due: the earliest scheduled command, a
    /// saga's sleep, or a wait's timeout. `None`: nothing waits on the clock.
    #[must_use]
    pub fn next_wake(&self) -> Option<Timestamp> {
        self.shared()
            .borrow()
            .next_due()
            .map(Timestamp::from_millis)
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
    pub async fn settle(&self) -> Result<(), SettleError> {
        let scheduler = RefCell::new(InOrder);
        let settled = poll_fn(|cx| {
            if self.driving.replace(true) {
                return Poll::Ready(Err(SettleError::Reentered));
            }
            let polled = drive(self.shared(), &scheduler, cx);
            self.driving.set(false);
            polled.map_err(SettleError::from)
        })
        .await;
        // A run may have ended: what waits on one looks again.
        self.wake();
        settled
    }

    /// Every failure of the run so far, oldest first: a policy's reaction,
    /// a scheduled command or a projection's handler that died, a view or a
    /// projection that broke its declaration, or a compaction due after a
    /// commit that failed.
    #[must_use]
    pub fn failures(&self) -> Vec<Failure> {
        let inner = self.shared().borrow();
        inner.failures.iter().cloned().map(Failure).collect()
    }

    /// Every saga run that died so far, oldest first.
    #[must_use]
    pub fn deaths(&self) -> Vec<SagaDeath> {
        let inner = self.shared().borrow();
        (inner.deaths.iter())
            .map(|death| SagaDeath {
                saga: death.run.saga.clone(),
                key: death.run.key.clone(),
                defect: death.defect.clone(),
            })
            .collect()
    }

    /// Every event committed so far, in the order they were.
    #[must_use]
    pub fn commits(&self) -> Vec<Committed> {
        let inner = self.shared().borrow();
        (inner.commits.iter())
            .map(|&(place, seq)| Committed {
                stream: inner.streams[place].source.clone(),
                seq,
            })
            .collect()
    }
}
