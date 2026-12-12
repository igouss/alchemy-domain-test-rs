//! `cargo xtask gates [fast|full]`: every check, one heavy command at a time, each one's result
//! on a line of its own, and last `GATES: PASS (tier)` or `GATES: FAIL (the failed checks)`.

use crate::process::{cargo, logged};
use crate::rules::{self, Found};
use crate::tree::{Snapshot, mark_passed};
use crate::{Fallible, Tier, api, docs, refusals, say, traced, upstream, wasm};
use std::time::SystemTime;

/// What a check decided, and what to say of it.
pub(crate) struct Outcome {
    pub(crate) passed: bool,
    pub(crate) detail: String,
    /// Each problem it found, said under its line.
    pub(crate) problems: Found,
}

impl Outcome {
    pub(crate) fn of(passed: bool, detail: impl Into<String>) -> Outcome {
        Outcome { passed, detail: detail.into(), problems: Found::new() }
    }

    /// Passed when it found nothing; `kind` says what kind of barrier it is.
    fn found(problems: Found, kind: &str) -> Outcome {
        let detail = match problems.len() {
            0 => format!("ok ({kind})"),
            n => format!("{n} found ({kind})"),
        };
        Outcome { passed: problems.is_empty(), detail, problems }
    }
}

/// The checks that failed so far.
#[derive(Default)]
pub(crate) struct Gate {
    failed: Vec<&'static str>,
}

impl Gate {
    /// Says how the check `name` ended. A check that could not run (its command could not be
    /// started, a file it reads is missing) failed.
    pub(crate) fn record(
        &mut self,
        name: &'static str,
        outcome: Fallible<Outcome>,
    ) -> Fallible<()> {
        let outcome =
            outcome.unwrap_or_else(|error| Outcome::of(false, format!("could not run: {error}")));
        say(format!("{name}: {}", outcome.detail))?;
        for problem in &outcome.problems {
            say(format!("  {problem}"))?;
        }
        if !outcome.passed {
            self.failed.push(name);
        }
        Ok(())
    }
}

/// Runs every check of `tier`, then says the verdict: the last line, whatever went wrong, as an
/// error that stopped the run (a file that cannot be read, git that cannot be run) fails it.
pub(crate) fn run(tier: Tier) -> Fallible<bool> {
    let mut gate = Gate::default();
    if let Err(error) = check(tier, &mut gate) {
        gate.record("run", Err(error))?;
    }
    if gate.failed.is_empty() {
        say(format!("GATES: PASS ({})", tier.name()))?;
        Ok(true)
    } else {
        say(format!("GATES: FAIL ({})", gate.failed.join(" ")))?;
        Ok(false)
    }
}

/// Each check in order, each one's line said as it ends; on a full pass, the stamp.
fn check(tier: Tier, gate: &mut Gate) -> Fallible<()> {
    let started = SystemTime::now();
    let files = rules::files()?;
    say(format!("lines: {}", rules::line_counts(&files)?))?;
    let start = Snapshot::take()?;
    say(format!("tree: {}", start.tree))?;
    gate.record("lint-tables", rules::lint_tables().map(|found| Outcome::found(found, "SOUND")))?;
    gate.record(
        "lint-config",
        rules::lint_config(&files).map(|found| Outcome::found(found, "SOUND")),
    )?;
    gate.record("size", rules::sizes(&files).map(|found| Outcome::found(found, "SOUND")))?;
    gate.record(
        "tripwire",
        rules::tripwire(&files).map(|(found, rs, toml)| {
            let mut outcome = Outcome::found(found, "TRIPWIRE");
            outcome.detail = format!("rs={rs} toml={toml}: {}", outcome.detail);
            outcome
        }),
    )?;
    gate.record("doc-blocks", docs::blocks(&files).map(|found| Outcome::found(found, "SOUND")))?;
    gate.record("fmt", plain("fmt", ["fmt", "--all", "--check"]))?;
    gate.record("test", test())?;
    gate.record("refusals", refused())?;
    gate.record(
        "claims",
        traced::claims(&files, started)
            .map(|(found, tags)| counted(found, tags, "tags", "RESIDUE")),
    )?;
    gate.record("clippy", clippy_forbidding())?;
    gate.record(
        "clippy-wasm-host",
        clippy("clippy-wasm-host", &["--package", WASM, "--all-targets"]),
    )?;
    gate.record(
        "clippy-wasm",
        clippy(
            "clippy-wasm",
            &["--manifest-path", "wasm/Cargo.toml", "--target", "wasm32-unknown-unknown"],
        ),
    )?;
    gate.record("doc", doc())?;
    gate.record("public-api", api::differences().map(|found| Outcome::found(found, "SOUND")))?;
    if tier == Tier::Full {
        if wasm::run(gate)? {
            gate.record(
                "traced",
                upstream::traced(&files, started).map(|(found, counts)| {
                    let mut outcome = Outcome::found(found, "SOUND");
                    outcome.detail = format!("{counts}: {}", outcome.detail);
                    outcome
                }),
            )?;
        } else {
            say("traced: not run (no conformance results from this run)")?;
        }
    } else {
        say("wasm+conformance: skipped (fast tier)")?;
    }
    let end = Snapshot::take()?;
    let unchanged = end == start;
    let detail = if unchanged { "ok".to_string() } else { format!("the tree is {} now", end.tree) };
    gate.record("tree-unchanged", Ok(Outcome::of(unchanged, detail)))?;
    if tier == Tier::Full && gate.failed.is_empty() {
        let stamped =
            mark_passed(&start.tree).map(|()| Outcome::of(true, format!("ok ({})", start.tree)));
        gate.record("stamp", stamped)?;
    }
    Ok(())
}

/// The refusals' fixtures, each refused as kept.
fn refused() -> Fallible<Outcome> {
    refusals::check().map(|(found, fixtures)| counted(found, fixtures, "fixtures", "SOUND"))
}

/// `cargo xtask refusals`: the refusals' check alone, its line as the gate says it.
pub(crate) fn refusals_only() -> Fallible<bool> {
    let mut gate = Gate::default();
    gate.record("refusals", refused())?;
    Ok(gate.failed.is_empty())
}

/// A check's outcome, with how many things it checked.
fn counted(found: Found, checked: usize, what: &str, kind: &str) -> Outcome {
    let mut outcome = Outcome::found(found, kind);
    outcome.detail = format!("{what}={checked}: {}", outcome.detail);
    outcome
}

/// A cargo command whose exit code is its outcome.
fn plain<'a>(name: &str, args: impl IntoIterator<Item = &'a str>) -> Fallible<Outcome> {
    let ran = logged(name, cargo(args)?)?;
    Ok(Outcome::of(ran.succeeded(), ran.exit()))
}

/// The workspace's tests, and the sum of their `test result` lines.
fn test() -> Fallible<Outcome> {
    let ran = logged("test", cargo(["test", "-j4", "--workspace", "--no-fail-fast"])?)?;
    let mut sums = [0_u64; 3];
    for line in ran.output()?.lines().filter(|line| line.starts_with("test result:")) {
        let words: Vec<&str> = line.split_whitespace().collect();
        for (sum, label) in sums.iter_mut().zip(["passed;", "failed;", "ignored;"]) {
            let count =
                words.windows(2).find(|pair| pair[1] == label).map(|pair| pair[0].parse::<u64>());
            *sum += count.transpose()?.unwrap_or(0);
        }
    }
    let [passed, failed, ignored] = sums;
    Ok(Outcome::of(
        ran.succeeded(),
        format!("{} {passed} passed {failed} failed {ignored} ignored", ran.exit()),
    ))
}

/// The wasm binding's package. wasm-bindgen 0.2.130 expands its `extern "C"` import blocks with
/// an allow of `clippy::all`, `clippy::nursery`, `clippy::pedantic` and `clippy::restriction`,
/// which a forbidden clippy lint refuses (E0453): the binding is linted at the workspace's `deny`.
const WASM: &str = "alchemy-domain-test-wasm";

/// Clippy on every crate but the wasm binding, each lint the workspace denies forbidden: an
/// `allow` or `expect` of one in the source is a compile error (E0453), not a quiet exception.
fn clippy_forbidding() -> Fallible<Outcome> {
    let lints = rules::denied_clippy_lints()?;
    let mut args = vec!["--workspace", "--exclude", WASM, "--all-targets", "--"];
    for lint in &lints {
        args.extend(["--forbid", lint.as_str()]);
    }
    let mut outcome = clippy("clippy", &args)?;
    outcome.detail = format!("{} forbidden={}", outcome.detail, lints.len());
    Ok(outcome)
}

/// Clippy, which passes when it exits 0 and warns of nothing.
fn clippy(name: &str, args: &[&str]) -> Fallible<Outcome> {
    let ran = logged(name, cargo(["clippy", "-j4"].iter().chain(args).copied())?)?;
    let warnings = ran.output()?.lines().filter(|line| line.starts_with("warning")).count();
    Ok(Outcome::of(ran.succeeded() && warnings == 0, format!("{} warnings={warnings}", ran.exit())))
}

/// The workspace's docs, any rustdoc warning an error.
fn doc() -> Fallible<Outcome> {
    let mut doc = cargo(["doc", "-j4", "--workspace", "--no-deps"])?;
    doc.env("RUSTDOCFLAGS", "-D warnings");
    let ran = logged("doc", doc)?;
    Ok(Outcome::of(ran.succeeded(), ran.exit()))
}
