//! Session lifecycle and carried request context for a driver sequence.

use crate::Defect;
use crate::Timestamp;
use crate::driver::Driver;
use crate::model::Services;
use std::fmt;

use super::super::contexts::{Contexts, Pick, carry};
use super::counterexample::{Did, Side, provided};

#[derive(Clone, Copy)]
pub(super) enum WhichAct {
    Preamble(usize),
    Search(usize),
}

/// What a sequence is doing, kept while a driver runs it: what a panic in
/// the driver's code reports. It is said only when it panics.
#[derive(Clone, Copy)]
pub(super) enum Doing {
    Starting(Side),
    Clock(Side, Timestamp, bool),
    /// Sending a side the act at this index.
    Sending(Side, WhichAct),
    /// Checking the system against the invariant at this index.
    Checking(usize, bool),
    /// Asking a side the probe at this index.
    Probing(Side, usize, bool),
}

/// A session of a side that did not start: what ends the search.
pub(super) struct NoSession {
    pub(super) side: Side,
    pub(super) defect: Defect,
}

impl fmt::Display for NoSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = match self.side {
            Side::System => "system",
            Side::Reference => "reference",
        };
        write!(f, "the {side} could not start a session: {}", self.defect)
    }
}

/// State of the reference session across a sequence.
pub(super) enum ReferenceSession<'r, R: Driver> {
    None,
    Active { driver: &'r R, session: R::Session },
    Diverged,
}

impl<'r, R: Driver> ReferenceSession<'r, R> {
    pub(super) fn active_mut(&mut self) -> Option<(&'r R, &mut R::Session)> {
        match self {
            Self::Active { driver, session } => Some((*driver, session)),
            Self::None | Self::Diverged => None,
        }
    }

    pub(super) async fn diverge(&mut self) {
        if let Self::Active { driver, session } = std::mem::replace(self, Self::Diverged) {
            driver.stop(session).await;
        }
    }

    pub(super) async fn stop(self) {
        if let Self::Active { driver, session } = self {
            driver.stop(session).await;
        }
    }
}

/// The values the story provided last, paired with the services they build so
/// the two can never drift out of sync.
pub(super) struct CarriedContext {
    picks: Vec<Pick>,
    pub(super) services: Services,
}

impl CarriedContext {
    pub(super) fn new(contexts: &Contexts, picks: Vec<Pick>) -> Self {
        let services = contexts.services(&picks);
        Self { picks, services }
    }

    pub(super) fn update(&mut self, contexts: &Contexts, picks: &[Pick], trace: &mut Vec<Did>) {
        if carry(&mut self.picks, picks) {
            provided(trace, contexts.step(picks));
            self.services = contexts.services(&self.picks);
        }
    }
}

pub(super) struct Sessions<'r, S, R: Driver> {
    pub(super) system: S,
    /// The reference and its session, while it is compared with: until they diverge.
    pub(super) reference: ReferenceSession<'r, R>,
    /// The latest time the sequence set the clock to.
    pub(super) clock: Option<Timestamp>,
    /// The values the story provided last and the services they make.
    pub(super) carried: CarriedContext,
}
