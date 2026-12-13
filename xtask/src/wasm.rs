//! The full tier's checks of the wasm binding: a fresh build of both packages, the smoke test and
//! the conformance run on them, each held to the counts in `xtask/expected.toml`. Nothing is
//! checked against a build this run did not make.

use crate::expected::Expected;
use crate::outcome::{Gate, Outcome};
use crate::process::{command, logged, read};
use crate::{Fallible, root, say};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The full tier's first check: `ALCHEMY_REPO` names upstream's checkout, which the conformance run
/// reads its tests from, so a run without it fails before anything is built.
pub(crate) fn upstream() -> Outcome {
    match std::env::var_os("ALCHEMY_REPO").filter(|repo| !repo.is_empty()) {
        Some(repo) => Outcome::of(true, format!("ALCHEMY_REPO={}", repo.to_string_lossy())),
        None => Outcome::of(
            false,
            "ALCHEMY_REPO is not set: point it at a checkout of upstream, at the commit \
             conformance/upstream.toml names (conformance/README.md)",
        ),
    }
}

/// The counts `xtask/expected.toml` holds the smoke test and the conformance run to, as each
/// prints them.
struct Wanted {
    smoke: String,
    conformance: String,
}

fn wanted() -> Fallible<Wanted> {
    let expected = Expected::read()?;
    let count = |table: &str, key: &str| expected.count(&[table, key]);
    Ok(Wanted {
        smoke: format!(
            "{} passed, {} failed",
            count("smoke", "passed")?,
            count("smoke", "failed")?
        ),
        conformance: format!(
            r#"{{"passed":{},"ranOnWasm":{},"failed":{},"skipped":{}}}"#,
            count("conformance", "passed")?,
            count("conformance", "ran_on_wasm")?,
            count("conformance", "failed")?,
            count("conformance", "skipped")?,
        ),
    })
}

/// Builds, then runs the smoke test and the conformance run, each recorded; true when this run
/// wrote conformance results.
pub(crate) fn run(gate: &mut Gate) -> Fallible<bool> {
    let start = SystemTime::now();
    let built = build(start);
    let fresh = built.as_ref().is_ok_and(|outcome| outcome.passed);
    gate.record("wasm-build", built)?;
    if !fresh {
        say("smoke, conformance: not run (no fresh wasm build to run them on)")?;
        return Ok(false);
    }
    let wanted = wanted();
    let (smoke_wanted, conformance_wanted) = match &wanted {
        Ok(wanted) => (Ok(wanted.smoke.as_str()), Ok(wanted.conformance.as_str())),
        Err(error) => (Err(error.to_string()), Err(error.to_string())),
    };
    gate.record("smoke", smoke_wanted.map_err(Into::into).and_then(smoke))?;
    gate.record(
        "conformance",
        conformance_wanted.map_err(Into::into).and_then(|wanted| conformance(start, wanted)),
    )?;
    Ok(fresh_results(start)? == RESULTS.len())
}

/// wasm/build.sh: it exits 0, says it built both packages, and both `_bg.wasm` files are newer
/// than `start`.
fn build(start: SystemTime) -> Fallible<Outcome> {
    let ran = logged("wasm-build", command(root()?.join("wasm/build.sh"))?)?;
    let built = ran.output()?.lines().filter(|line| line.starts_with("built ")).count();
    let (mut fresh, mut stale) = (0, 0);
    for dir in ["wasm/pkg", "wasm/pkg-test"] {
        for entry in std::fs::read_dir(root()?.join(dir))? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().ends_with("_bg.wasm") {
                if entry.metadata()?.modified()? > start { fresh += 1 } else { stale += 1 }
            }
        }
    }
    let passed = ran.succeeded() && built == 2 && fresh == 2 && stale == 0;
    Ok(ran.outcome(passed, format!("{} built={built} fresh={fresh} stale={stale}", ran.exit())))
}

/// wasm/smoke.mjs: it exits 0, and its last count (`N passed, M failed`) is the expected one.
fn smoke(wanted: &str) -> Fallible<Outcome> {
    let mut node = command("node")?;
    node.arg("wasm/smoke.mjs");
    let ran = logged("smoke", node)?;
    let output = ran.output()?;
    let counted =
        output.lines().rev().find(|line| line.contains(" passed, ") && line.ends_with(" failed"));
    let counted = counted.unwrap_or("no count");
    let passed = ran.succeeded() && counted == wanted;
    Ok(ran.outcome(passed, format!("{} {counted} (expected {wanted})", ran.exit())))
}

/// `npm run report:wasm` in conformance/: it exits 0, both of its results files are newer than
/// `start`, and scripts/count-wasm.mjs counts what is expected. Its evidence is its log and the
/// results, report and log it wrote in conformance/results/.
fn conformance(start: SystemTime, wanted: &str) -> Fallible<Outcome> {
    let mut npm = command("npm")?;
    npm.current_dir(root()?.join("conformance")).args([
        "run",
        "report:wasm",
        "--",
        "--maxWorkers=2",
    ]);
    let ran = logged("conformance", npm)?;
    let fresh = fresh_results(start)?;
    let mut count = command("node")?;
    count.args(["conformance/scripts/count-wasm.mjs", "conformance/results"]);
    let counted =
        if fresh == RESULTS.len() { read(count)?.trim().to_string() } else { "not counted".into() };
    let passed = ran.succeeded() && fresh == RESULTS.len() && counted == wanted;
    let detail =
        format!("{} fresh={fresh}/{} {counted} (expected {wanted})", ran.exit(), RESULTS.len());
    let mut outcome = ran.outcome(passed, detail);
    outcome.evidence.extend(written(start)?);
    Ok(outcome)
}

/// The results, reports and logs of conformance/results/ newer than `start`.
fn written(start: SystemTime) -> Fallible<Vec<PathBuf>> {
    let mut written = Vec::new();
    for entry in std::fs::read_dir(root()?.join("conformance/results"))? {
        let path = entry?.path();
        let kind = path.extension().and_then(|ext| ext.to_str());
        if matches!(kind, Some("json" | "md" | "log")) && newer(&path, start)? {
            written.push(path);
        }
    }
    Ok(written)
}

/// The files of conformance/results/ a run writes.
const RESULTS: [&str; 2] = ["wasm-story.json", "wasm-story.trace.jsonl"];

/// How many of `RESULTS` are newer than `start`.
fn fresh_results(start: SystemTime) -> Fallible<usize> {
    let results = root()?.join("conformance/results");
    let mut fresh = 0;
    for name in RESULTS {
        if newer(&results.join(name), start)? {
            fresh += 1;
        }
    }
    Ok(fresh)
}

fn newer(path: &Path, start: SystemTime) -> Fallible<bool> {
    Ok(path.exists() && std::fs::metadata(path)?.modified()? > start)
}
