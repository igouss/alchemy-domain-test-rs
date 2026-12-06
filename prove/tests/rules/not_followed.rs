//! What the prover does not follow is reported: `NotTranslated` with the
//! line where it is known, `Unknown`, `Misread`.

use super::Tally;
use alchemy_domain_prove::{Limits, Prove};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Verdict;
use std::collections::HashMap;

pub struct Tallies;

impl Aggregate for Tallies {
    const NAME: &'static str = "Tallies";
    type State = Tally;
    type Event = Int;
    // A list nested in a list: one entry per command still, in the order listed.
    type Commands = ((Bucket, Peek, Label), (Drain, Flaky));
    fn evolve(_: Tally, seen: &Int, _: &Envelope<'_>) -> Tally {
        Tally { seen: *seen }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", |t| t.seen >= 0)]
    }
}

/// Looks the amount up in a `HashMap` keyed by known values: an amount of 5
/// finds a negative tally.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Bucket {
    pub amount: Int,
}

command!(Bucket, Never);

impl Handles<Bucket> for Tallies {
    fn target(_: &Bucket) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, command: &Bucket, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        let buckets: HashMap<Int, Int> =
            HashMap::from([(Int::new(5), Int::new(-1)), (Int::new(7), Int::new(1))]);
        Ok(vec![
            buckets.get(&command.amount).copied().unwrap_or(Int::ZERO),
        ])
    }
    fn reply(_: &<Tallies as Aggregate>::State, _: &Bucket) {}
}

/// Reads the amount out as an `i64`.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Peek {
    pub amount: Int,
}

command!(Peek, Never);

impl Handles<Peek> for Tallies {
    fn target(_: &Peek) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, command: &Peek, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        let amount = command.amount.get();
        Ok(vec![Int::new(amount.unsigned_abs().min(9).cast_signed())])
    }
    fn reply(_: &<Tallies as Aggregate>::State, _: &Peek) {}
}

/// Formats the amount into text and parses it back.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Label {
    pub amount: Int,
}

command!(Label, Never);

impl Handles<Label> for Tallies {
    fn target(_: &Label) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, command: &Label, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        let text = format!("{}", command.amount);
        Ok(vec![Int::from(i64::try_from(text.len()).unwrap())])
    }
    fn reply(_: &<Tallies as Aggregate>::State, _: &Label) {}
}

/// Counts down a loop over a symbolic bound: no path ends within the depth limit.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Drain {
    pub times: Int,
}

command!(Drain, Never);

impl Handles<Drain> for Tallies {
    fn target(_: &Drain) -> String {
        "one".to_string()
    }
    fn decide(state: &Tally, command: &Drain, _: &Cx<'_>) -> Result<Vec<Int>, Never> {
        let mut left = command.times;
        let mut seen = state.seen;
        while left > 0 {
            left -= 1;
            seen += 1;
        }
        Ok(vec![seen])
    }
    fn reply(_: &<Tallies as Aggregate>::State, _: &Drain) {}
}

/// Reads a global counter: takes another path when run again.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Flaky {
    pub amount: Int,
}

command!(Flaky, &'static str);

static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Handles<Flaky> for Tallies {
    fn target(_: &Flaky) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, command: &Flaky, _: &Cx<'_>) -> Result<Vec<Int>, &'static str> {
        if CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 2 == 0 {
            if command.amount > 0 {
                Ok(vec![command.amount])
            } else {
                Err("not positive")
            }
        } else if command.amount > 5 {
            Ok(vec![command.amount])
        } else {
            Err("too small")
        }
    }
    fn reply(_: &<Tallies as Aggregate>::State, _: &Flaky) {}
}

#[test]
fn what_cannot_be_followed_is_reported() {
    let report = Prove::<Tallies>::new()
        .limits(Limits {
            max_depth: 40,
            ..Limits::default()
        })
        .run();
    // Every command the nested list holds is proved, in the order listed.
    let commands: Vec<&str> = report.commands.iter().map(|c| c.command).collect();
    assert_eq!(commands, ["Bucket", "Peek", "Label", "Drain", "Flaky"]);
    // A map keyed by symbolic values is followed: the lookup of a known key
    // with a symbolic one branches on each key's equality.
    let Verdict::Violated(found) = report.verdict("NonNegative", "Bucket").unwrap() else {
        panic!("the amount that finds a negative tally breaks the rule")
    };
    assert_eq!(found.command, "Bucket { amount: 5 }");
    // An operator knows its caller: the domain's line.
    let Verdict::NotTranslated {
        at: Some(site),
        reason,
    } = report.verdict("NonNegative", "Peek").unwrap()
    else {
        panic!("reading a symbolic value out is not followed, at its line")
    };
    assert_eq!(reason, "a symbolic Int read as an i64");
    assert!(
        site.file.ends_with("not_followed.rs") && site.line > 0,
        "{site}"
    );
    // Formatting passes on no caller: no line, rather than one that is not the domain's.
    let Verdict::NotTranslated { at: None, reason } =
        report.verdict("NonNegative", "Label").unwrap()
    else {
        panic!("formatting is not followed")
    };
    assert_eq!(reason, "a symbolic Int formatted ({:?} or {})");
    let Verdict::Unknown(reason) = report.verdict("NonNegative", "Drain").unwrap() else {
        panic!("the loop never ends")
    };
    assert_eq!(
        reason,
        "a path takes more than 40 decisions (a loop over a symbolic bound?)"
    );
    let Verdict::Misread(reason) = report.verdict("NonNegative", "Flaky").unwrap() else {
        panic!("{report}")
    };
    assert_eq!(
        reason,
        "decision 5 was Branch at prove/tests/rules/not_followed.rs:127 the first time, and Branch at prove/tests/rules/not_followed.rs:132 when run again"
    );
}
