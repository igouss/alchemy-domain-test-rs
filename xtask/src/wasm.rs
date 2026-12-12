//! The full tier's checks of the wasm binding: a fresh build of both packages, the smoke test and
//! the conformance run on them, each held to the counts in `xtask/expected.toml`. Nothing is
//! checked against a build this run did not make.

use crate::gates::{Gate, Outcome};
use crate::process::{command, logged, read};
use crate::{Fallible, root, say};
use std::path::Path;
use std::time::SystemTime;
use toml_edit::DocumentMut;

/// The counts in `xtask/expected.toml`.
struct Expected {
    smoke: String,
    conformance: String,
}

fn expected() -> Fallible<Expected> {
    let path = root()?.join("xtask/expected.toml");
    let doc = std::fs::read_to_string(&path)?.parse::<DocumentMut>()?;
    let count = |table: &str, key: &str| -> Fallible<i64> {
        let value = doc.get(table).and_then(|t| t.get(key)).and_then(toml_edit::Item::as_integer);
        value.ok_or_else(|| format!("{}: no {table}.{key}", path.display()).into())
    };
    Ok(Expected {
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
    let expected = expected();
    let (smoke_wanted, conformance_wanted) = match &expected {
        Ok(expected) => (Ok(expected.smoke.as_str()), Ok(expected.conformance.as_str())),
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
    Ok(Outcome::of(passed, format!("{} built={built} fresh={fresh} stale={stale}", ran.exit())))
}

/// wasm/smoke.mjs: it exits 0, and its last count (`57 passed, 0 failed`) is the expected one.
fn smoke(wanted: &str) -> Fallible<Outcome> {
    let mut node = command("node")?;
    node.arg("wasm/smoke.mjs");
    let ran = logged("smoke", node)?;
    let output = ran.output()?;
    let counted =
        output.lines().rev().find(|line| line.contains(" passed, ") && line.ends_with(" failed"));
    let counted = counted.unwrap_or("no count");
    let passed = ran.succeeded() && counted == wanted;
    Ok(Outcome::of(passed, format!("{} {counted} (expected {wanted})", ran.exit())))
}

/// `npm run report:wasm` in conformance/: it exits 0, both of its results files are newer than
/// `start`, and scripts/count-wasm.mjs counts what is expected.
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
    Ok(Outcome::of(passed, detail))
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
