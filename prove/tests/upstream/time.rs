//! Mirrors `test/Time.test.ts`: rules about time, written with
//! `Timestamp` and `Duration`, and with the clock, which inside `decide` is
//! the time the command is handled at (`cx.now()`).

use alchemy_domain_prove::Prove;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Verdict;
use std::time::Duration;

/// How long a grant or a renewal runs.
const TERM: Duration = Duration::from_hours(30 * 24);
const HOUR: Duration = Duration::from_hours(1);

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct LeaseState {
    pub until: Timestamp,
}

impl Default for LeaseState {
    fn default() -> LeaseState {
        LeaseState {
            until: Timestamp::from_millis(0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum LeaseEvent {
    Granted { until: Timestamp },
    Renewed { until: Timestamp },
    Cut { until: Timestamp },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Lapsed;

/// A lease that runs until a time. Its rule is about times, and its
/// commands read the clock.
pub struct Lease;

impl Aggregate for Lease {
    const NAME: &'static str = "Lease";
    type State = LeaseState;
    type Event = LeaseEvent;
    type Commands = (Grant, Renew, Trim);
    fn evolve(_: LeaseState, event: &LeaseEvent, _: &Envelope<'_>) -> LeaseState {
        let (LeaseEvent::Granted { until }
        | LeaseEvent::Renewed { until }
        | LeaseEvent::Cut { until }) = event;
        LeaseState { until: *until }
    }
    fn transitions() -> Vec<Transition<LeaseState>> {
        vec![Transition::new("TheLeaseNeverShortens", |before, after| {
            after.until >= before.until
        })]
    }
}

/// A new lease, from now. (Upstream's runs the command's `days`: a time
/// here moves by a `Duration`, which is never symbolic.)
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Grant {
    pub id: Str,
}

impl Command for Grant {
    const NAME: &'static str = "Grant";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Grant> for Lease {
    fn target(command: &Grant) -> String {
        command.id.to_string()
    }
    fn decide(lease: &LeaseState, _: &Grant, cx: &Cx<'_>) -> Result<Vec<LeaseEvent>, Never> {
        // A lease still running is left as it is: a new one starts now.
        Ok(if lease.until > cx.now() {
            Vec::new()
        } else {
            vec![LeaseEvent::Granted {
                until: cx.now() + TERM,
            }]
        })
    }
    fn reply(_: &LeaseState, _: &Grant) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Renew {
    pub id: Str,
}

impl Command for Renew {
    const NAME: &'static str = "Renew";
    type Rejection = Lapsed;
    type Reply = ();
}

impl Handles<Renew> for Lease {
    fn target(command: &Renew) -> String {
        command.id.to_string()
    }
    fn decide(lease: &LeaseState, _: &Renew, cx: &Cx<'_>) -> Result<Vec<LeaseEvent>, Lapsed> {
        if lease.until <= cx.now() {
            return Err(Lapsed);
        }
        Ok(vec![LeaseEvent::Renewed {
            until: lease.until + TERM,
        }])
    }
    fn reply(_: &LeaseState, _: &Renew) {}
}

/// A lease still running loses an hour: the rule is broken.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Trim {
    pub id: Str,
}

impl Command for Trim {
    const NAME: &'static str = "Trim";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Trim> for Lease {
    fn target(command: &Trim) -> String {
        command.id.to_string()
    }
    fn decide(lease: &LeaseState, _: &Trim, cx: &Cx<'_>) -> Result<Vec<LeaseEvent>, Never> {
        Ok(if lease.until > cx.now() {
            vec![LeaseEvent::Cut {
                until: lease.until - HOUR,
            }]
        } else {
            Vec::new()
        })
    }
    fn reply(_: &LeaseState, _: &Trim) {}
}

fn at(iso: &str) -> Timestamp {
    Timestamp::parse(iso).expect("a time")
}

/// The time a lease runs until, as a counterexample shows its state.
fn until(state: &str) -> Timestamp {
    (state.strip_prefix("LeaseState { until: "))
        .and_then(|rest| rest.strip_suffix(" }"))
        .and_then(Timestamp::parse)
        .unwrap_or_else(|| panic!("a lease: {state}"))
}

/// Mirrors "times are compared, moved and measured, and the clock in decide
/// is the command's time". (Upstream's `ARenewalAddsATerm` reads the
/// command, which a transition here does not.)
#[test]
fn times_are_compared_and_moved_and_the_clock_in_decide_is_the_commands_time() {
    let proof = Prove::<Lease>::new().run();
    let fits: Vec<_> = (proof.fits.commands.iter())
        .map(|row| (row.command, row.verdict.label()))
        .collect();
    // A renewal of a lease that runs to the last year a `Timestamp` parses
    // runs past it: a state no proof starts from, so the proofs do not follow
    // one another. Upstream's `DateTime` has no last year.
    assert_eq!(
        fits,
        [
            ("Grant", "proved"),
            ("Renew", "violated"),
            ("Trim", "proved")
        ],
        "{proof}"
    );
    let Verdict::Violated(past) = &proof.fits.commands[1].verdict else {
        panic!("{proof}")
    };
    assert_eq!(
        past.after,
        "LeaseState { until: 10000-01-01T20:58:25.665Z }"
    );
    // `Grant` adds a term to the `now` it is given; `Renew` to the lease's end.
    for command in ["Grant", "Renew"] {
        assert!(
            (proof.verdict("TheLeaseNeverShortens", command)).is_some_and(Verdict::is_proved),
            "{proof}"
        );
    }
    // `Trim` takes an hour off a lease still running.
    let Some(Verdict::Violated(found)) = proof.verdict("TheLeaseNeverShortens", "Trim") else {
        panic!("{proof}")
    };
    // The real code did the same at that time, whatever the time is today.
    let now = Timestamp::parse(&found.now).expect("the clock as a time");
    assert!(until(&found.state) > now, "{proof}");
    assert_eq!(until(&found.after), until(&found.state) - HOUR, "{proof}");
    assert_eq!(
        (
            found.state.as_str(),
            found.now.as_str(),
            found.after.as_str()
        ),
        (
            "LeaseState { until: 1970-01-01T00:00:00.039Z }",
            "1970-01-01T00:00:00.038Z",
            "LeaseState { until: 1969-12-31T23:00:00.039Z }"
        )
    );
}

/// Mirrors "a predicted decision reads the clock as the time it is
/// predicted at": `decide` called with the time to predict it at.
#[test]
fn a_decision_reads_the_clock_as_the_time_it_is_made_at() {
    // The lease runs until after `now`, and ran out long before today.
    let services = Services::default();
    let cx = Cx::new(at("2001-01-01T00:00:00Z"), "predicted", &services).at_version(1);
    let lease = LeaseState {
        until: at("2001-01-01T02:00:00Z"),
    };
    assert_eq!(
        <Lease as Handles<Trim>>::decide(&lease, &Trim { id: "l-1".into() }, &cx),
        Ok(vec![LeaseEvent::Cut {
            until: at("2001-01-01T01:00:00Z"),
        }])
    );
}

/// Mirrors "a command reads the clock as the time it is handled at".
#[test]
fn a_command_reads_the_clock_as_the_time_it_is_handled_at() {
    let lease = Lease::at("l-1");
    Story::new(
        Model::builder("Leases")
            .aggregate::<Lease>()
            .build()
            .unwrap(),
    )
    .scenario()
    // The lease is still running today, and has run out at the time of the commands.
    .given(
        &lease,
        [LeaseEvent::Granted {
            until: at("2100-01-01T00:00:00Z"),
        }],
    )
    .clock(at("2200-01-01T00:00:00Z"))
    .when(Renew { id: "l-1".into() })
    .rejected(Lapsed)
    .when(Trim { id: "l-1".into() })
    .state(
        &lease,
        LeaseState {
            until: at("2100-01-01T00:00:00Z"),
        },
    )
    .check();
}
