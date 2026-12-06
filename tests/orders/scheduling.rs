//! A scheduled command fires when it is due: a trial expires after fourteen
//! days, unless it was converted first.

use super::{ConvertTrial, NotRunning, Trial, TrialEvent, start, trial_started, trials};
use alchemy_domain_test::prelude::*;
use std::time::Duration;

#[test]
fn a_trial_expires_after_fourteen_days() {
    let t1 = Trial::at("t-1");
    Story::new(trials())
        .scenario()
        .when(start("t-1"))
        .then(&t1, [trial_started("t-1")])
        .advance(Duration::from_hours(312))
        .then_nothing(&t1)
        .advance(Duration::from_hours(24))
        .then(&t1, [TrialEvent::TrialExpired])
        .when(ConvertTrial { id: "t-1".into() })
        .rejected(NotRunning)
        .check();
}

#[test]
fn a_converted_trial_never_expires() {
    let t1 = Trial::at("t-1");
    Story::new(trials())
        .scenario()
        .when(start("t-1"))
        .when(ConvertTrial { id: "t-1".into() })
        .then(&t1, [trial_started("t-1"), TrialEvent::TrialConverted])
        .clock(Timestamp::parse("2026-03-01T00:00:00Z").expect("a time"))
        .then_nothing(&t1)
        .check();
}
