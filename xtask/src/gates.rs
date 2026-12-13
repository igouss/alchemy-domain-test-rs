//! `cargo xtask gates [fast|full]`: every check, one heavy command at a time, each one's result
//! on a line of its own, and last `GATES: PASS (tier)` or `GATES: FAIL (the failed checks)`.

use crate::expected::{self, Expected};
use crate::process::{cargo, command, logged};
use crate::rules::{self, Found};
use crate::traced::Listed;
use crate::tree::{Snapshot, mark_passed};
use crate::{
    Fallible, Tier, api, comments, derived, docs, examples, refusals, say, target_dir, traced,
    typed_errors, upstream, wasm,
};
use std::process::Command;
use std::time::SystemTime;
use toml_edit::Item;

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
    pub(crate) fn found(problems: Found, kind: &str) -> Outcome {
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
    failed: Vec<String>,
}

impl Gate {
    /// Says how the check `name` ended. A check that could not run (its command could not be
    /// started, a file it reads is missing) failed.
    pub(crate) fn record(&mut self, name: &str, outcome: Fallible<Outcome>) -> Fallible<()> {
        let outcome =
            outcome.unwrap_or_else(|error| Outcome::of(false, format!("could not run: {error}")));
        say(format!("{name}: {}", outcome.detail))?;
        for problem in &outcome.problems {
            say(format!("  {problem}"))?;
        }
        if !outcome.passed {
            self.failed.push(name.to_string());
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
    if tier == Tier::Full {
        let upstream = wasm::upstream();
        let ready = upstream.passed;
        gate.record("upstream", Ok(upstream))?;
        if !ready {
            return Ok(());
        }
    }
    gate.record("lint-tables", rules::lint_tables().map(|found| Outcome::found(found, "SOUND")))?;
    gate.record(
        "lint-config",
        rules::lint_config(&files).map(|found| Outcome::found(found, "SOUND")),
    )?;
    gate.record("size", rules::sizes(&files).map(|found| Outcome::found(found, "SOUND")))?;
    gate.record("home-paths", home_paths())?;
    gate.record(
        "tripwire",
        rules::tripwire(&files).map(|(found, rs, toml)| {
            let mut outcome = Outcome::found(found, "TRIPWIRE");
            outcome.detail = format!("rs={rs} toml={toml}: {}", outcome.detail);
            outcome
        }),
    )?;
    gate.record("typed-errors", typed_errors())?;
    gate.record(
        "guide-sizes",
        docs::sizes(&files).map(|(found, under, counts)| {
            let mut outcome = counted(found, counts.guides, "guides", "SOUND");
            let named: Vec<String> =
                docs::NOT_GUIDES.iter().map(|(path, why)| format!("{path}: {why}")).collect();
            outcome.detail = format!(
                "not guides={} ({}), {}",
                counts.not_guides,
                named.join("; "),
                outcome.detail
            );
            outcome.problems.extend(under);
            outcome
        }),
    )?;
    gate.record("comments", comments::check(&files))?;
    gate.record("fmt", plain("fmt", ["fmt", "--all", "--check"]))?;
    for tests in test_runs() {
        gate.record(&tests.check, cargo([]).and_then(|cargo| test(&tests, cargo)))?;
    }
    gate.record("refusals", refused())?;
    on_the_logs(&files, started, gate)?;
    for features in &FEATURES {
        let name = features.check("clippy");
        gate.record(&name, clippy_forbidding(&name, features))?;
    }
    gate.record("clippy-wasm-host", clippy("clippy-wasm-host", &BINDING))?;
    let on_wasm32 = [&BINDING[..], &["--target", "wasm32-unknown-unknown"]].concat();
    gate.record("clippy-wasm", clippy("clippy-wasm", &on_wasm32))?;
    for features in &FEATURES {
        let name = features.check("doc");
        gate.record(&name, doc(&name, &features.args()))?;
    }
    gate.record("doc-wasm", doc("doc-wasm", &BINDING))?;
    gate.record("public-api", api::check())?;
    gate.record("derive-paths", derive_paths())?;
    if tier == Tier::Full {
        on_msrv(gate)?;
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

/// The checks run on the logs of this run's tests: every Rust block of the guides ran, every claim's
/// tag names a test that ran, and every thing to learn has an example that ran.
fn on_the_logs(files: &[String], started: SystemTime, gate: &mut Gate) -> Fallible<()> {
    let listed = Listed::read(started).map_err(|error| error.to_string());
    let listed = || -> Fallible<&Listed> { listed.as_ref().map_err(|error| error.as_str().into()) };
    gate.record(
        "doc-blocks",
        listed()
            .and_then(|listed| docs::blocks(files, listed))
            .map(|(found, rust)| counted(found, rust, "rust", "SOUND")),
    )?;
    gate.record(
        "claims",
        listed()
            .and_then(|listed| traced::claims(files, listed))
            .map(|(found, tags)| counted(found, tags, "tags", "RESIDUE")),
    )?;
    gate.record(
        "examples",
        listed().and_then(examples::check).map(|(found, examples)| {
            let mut outcome = Outcome::found(found, "SOUND");
            outcome.detail = format!(
                "own={} shared={} unshown={}: {}",
                examples.own, examples.shared, examples.unshown, outcome.detail
            );
            outcome
        }),
    )?;
    Ok(())
}

/// The paths the derives write, each an item a user learns. Run after `public-api`, which holds
/// the snapshot it reads to the API as it is.
pub(crate) fn derive_paths() -> Fallible<Outcome> {
    derived::check(&rules::files()?)
        .map(|(found, paths)| counted(found, paths, "paths", "TRIPWIRE"))
}

/// No `Result` in the workspace's own code fails with text.
pub(crate) fn typed_errors() -> Fallible<Outcome> {
    typed_errors::check(&rules::files()?).map(|found| Outcome::found(found, "TRIPWIRE"))
}

/// No tracked file holds a user's home directory.
pub(crate) fn home_paths() -> Fallible<Outcome> {
    rules::home_paths(&rules::files()?).map(|found| Outcome::found(found, "SOUND"))
}

/// The refusals' fixtures, each refused as kept.
pub(crate) fn refused() -> Fallible<Outcome> {
    refusals::check().map(|(found, fixtures)| counted(found, fixtures, "fixtures", "SOUND"))
}

/// `cargo xtask <check>`: one check alone, its lines as the gate says them.
pub(crate) fn alone(name: &'static str, outcome: Fallible<Outcome>) -> Fallible<bool> {
    checked(|gate| gate.record(name, outcome))
}

/// Whether the checks `run` records passed, their lines said as the gate says them.
pub(crate) fn checked(run: impl FnOnce(&mut Gate) -> Fallible<()>) -> Fallible<bool> {
    let mut gate = Gate::default();
    run(&mut gate)?;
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

/// A set of the main crate's features the workspace is tested, linted and documented with, each
/// in runs of its own. The wasm binding is left out of them: it turns `wasm` on, and is linted
/// and documented in runs of its own (`BINDING`).
pub(crate) struct Features {
    /// Its name: its key in `[tests]` of `xtask/expected.toml`, and its runs' (`test-prove`)
    /// but the default's (`test`).
    name: &'static str,
    feature: Option<&'static str>,
}

/// The default features, then the prover's: its tests are the default ones and its own.
pub(crate) const FEATURES: [Features; 2] = [
    Features { name: "default", feature: None },
    Features { name: "prove", feature: Some("alchemy-domain-test/prove") },
];

impl Features {
    /// What its run of `check` is called.
    pub(crate) fn check(&self, check: &str) -> String {
        match self.feature {
            None => check.to_string(),
            Some(_) => format!("{check}-{}", self.name),
        }
    }

    /// Cargo's arguments that pick the packages and the features.
    fn args(&self) -> Vec<&'static str> {
        let mut args = vec!["--workspace", "--exclude", WASM];
        args.extend(self.feature.iter().flat_map(|feature| ["--features", feature]));
        args
    }
}

/// A run of `cargo test`: its check's name, its key in `[tests]` of `xtask/expected.toml`, and
/// cargo's arguments that pick the packages and the features.
pub(crate) struct Tests {
    pub(crate) check: String,
    key: &'static str,
    args: Vec<&'static str>,
}

/// The workspace's tests with each set of features, then the main crate's unit tests with its
/// feature `wasm`: what only the binding needs is compiled with that feature alone, in modules
/// of its own, and so are their tests.
pub(crate) fn test_runs() -> Vec<Tests> {
    let mut runs: Vec<Tests> = FEATURES
        .iter()
        .map(|features| Tests {
            check: features.check("test"),
            key: features.name,
            args: features.args(),
        })
        .collect();
    runs.push(Tests {
        check: "test-wasm".to_string(),
        key: "wasm",
        args: vec![
            "--package",
            "alchemy-domain-test",
            "--lib",
            "--features",
            "alchemy-domain-test/wasm",
        ],
    });
    runs
}

/// The workspace's tests with each set of features on the oldest toolchain the published crates
/// support, `rust-version` in Cargo.toml (`test-msrv`, `test-msrv-prove`), in a target directory
/// of their own: they build with the workspace's lints, which no `--cap-lints` relaxes, and as
/// many pass as on the toolchain that runs the gate, the same pins.
pub(crate) fn on_msrv(gate: &mut Gate) -> Fallible<()> {
    for features in &FEATURES {
        let tests =
            Tests { check: features.check("test-msrv"), key: features.name, args: features.args() };
        gate.record(&tests.check, msrv_cargo().and_then(|cargo| test(&tests, cargo)))?;
    }
    Ok(())
}

/// Cargo on the toolchain `rust-version` names (`rustup run 1.95 cargo`), building in
/// `target/msrv` so it never invalidates the main build, with no `RUSTC` or `RUSTDOC` that would
/// name another toolchain's.
fn msrv_cargo() -> Fallible<Command> {
    let root = rules::manifest("Cargo.toml")?;
    let package = root.get("workspace").and_then(|workspace| workspace.get("package"));
    let version = package.and_then(|package| package.get("rust-version")).and_then(Item::as_str);
    let version = version.ok_or("Cargo.toml has no [workspace.package] rust-version")?;
    let mut cargo = command("rustup")?;
    cargo
        .args(["run", version, "cargo"])
        .env("CARGO_TARGET_DIR", target_dir()?.join("msrv"))
        .env_remove("RUSTC")
        .env_remove("RUSTDOC");
    Ok(cargo)
}

/// The tests a run picks, run by `cargo`, and the sum of their `test result` lines: it passes
/// when they pass, and as many pass as `xtask/expected.toml` pins, so no test goes unrun unseen.
fn test(tests: &Tests, mut cargo: Command) -> Fallible<Outcome> {
    let name = &tests.check;
    cargo.args([&["test", "-j4"][..], &tests.args, &["--no-fail-fast"]].concat());
    let ran = logged(name, cargo)?;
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
    let pinned = Expected::read()?.count(&["tests", tests.key])?;
    let mut outcome = Outcome::of(
        ran.succeeded(),
        format!("{} {passed} passed {failed} failed {ignored} ignored", ran.exit()),
    );
    if i64::try_from(passed)? != pinned {
        outcome.passed = false;
        outcome.problems.push(format!(
            "{name}: {passed} passed, pinned {pinned}: a change to the tests changes tests.{} in \
             {}, in the same commit",
            tests.key,
            expected::PATH,
        ));
    }
    Ok(outcome)
}

/// The wasm binding's package, the cdylib of the main crate's feature `wasm`.
const WASM: &str = "alchemy-domain-test-wasm";

/// Cargo's arguments that pick the wasm binding: the main crate with its feature `wasm`, and its
/// cdylib with `testPanic`. wasm-bindgen 0.2.130 expands its `extern "C"` import blocks with an
/// allow of `clippy::all`, `clippy::nursery`, `clippy::pedantic` and `clippy::restriction`, which
/// a forbidden clippy lint refuses (E0453): the binding is linted at the workspace's `deny`.
const BINDING: [&str; 6] = [
    "--package",
    "alchemy-domain-test",
    "--package",
    WASM,
    "--features",
    "alchemy-domain-test/wasm,alchemy-domain-test-wasm/test-panic",
];

/// Clippy on every crate but the wasm binding, with `features`, each lint the workspace denies
/// forbidden: an `allow` or `expect` of one in the source is a compile error (E0453), not a quiet
/// exception.
fn clippy_forbidding(name: &str, features: &Features) -> Fallible<Outcome> {
    let lints = rules::denied_clippy_lints()?;
    let mut args = features.args();
    args.extend(["--all-targets", "--"]);
    for lint in &lints {
        args.extend(["--forbid", lint.as_str()]);
    }
    let mut outcome = clippy(name, &args)?;
    outcome.detail = format!("{} forbidden={}", outcome.detail, lints.len());
    Ok(outcome)
}

/// Clippy, which passes when it exits 0 and warns of nothing.
fn clippy(name: &str, args: &[&str]) -> Fallible<Outcome> {
    let ran = logged(name, cargo(["clippy", "-j4"].iter().chain(args).copied())?)?;
    let warnings = ran.output()?.lines().filter(|line| line.starts_with("warning")).count();
    Ok(Outcome::of(ran.succeeded() && warnings == 0, format!("{} warnings={warnings}", ran.exit())))
}

/// The docs of the packages `args` picks, any rustdoc warning an error.
fn doc(name: &str, args: &[&str]) -> Fallible<Outcome> {
    let mut doc = cargo([&["doc", "-j4", "--no-deps"][..], args].concat())?;
    doc.env("RUSTDOCFLAGS", "-D warnings");
    let ran = logged(name, doc)?;
    Ok(Outcome::of(ran.succeeded(), ran.exit()))
}
