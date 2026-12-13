//! The refusals a user meets as compile errors, each pinned by what the compiler says: a fixture
//! per refusal in `xtask/refusals/`, compiled against the workspace's crates, and beside it the
//! first error's message line and its first note, which the compiler must print as kept, and
//! optionally the text it must not print anywhere.

use crate::process::{cargo, logged};
use crate::rules::Found;
use crate::{Fallible, root, state_dir, target_dir};
use std::fmt::Write;
use std::path::{Path, PathBuf};

const FIXTURES: &str = "xtask/refusals";

/// Each fixture that compiles, whose error is not the one kept beside it in `<fixture>.expected`, or
/// whose output holds a line of its `<fixture>.forbids`; the logs of those fixtures; and how many
/// fixtures there are.
pub(crate) fn check() -> Fallible<(Found, Vec<PathBuf>, usize)> {
    let fixtures = fixtures()?;
    let manifest = fixture_crate(&fixtures)?;
    let (mut found, mut logs) = (Found::new(), Vec::new());
    for fixture in &fixtures {
        let before = found.len();
        let name = stem(fixture)?;
        let mut check =
            cargo(["check", "-j4", "--offline", "--color", "never", "--bin", name.as_str()])?;
        check.arg("--manifest-path").arg(&manifest).env("CARGO_TARGET_DIR", target_dir()?);
        let ran = logged(&format!("refusals-{name}"), check)?;
        if ran.succeeded() {
            found.push(format!("{name}: compiles, and it is a refusal"));
            logs.push(ran.log);
            continue;
        }
        let output = ran.output()?;
        let said = said(&output);
        let kept = format!("{FIXTURES}/{name}.expected");
        match std::fs::read_to_string(root()?.join(&kept)) {
            Ok(expected) if expected.trim_end() == said => {}
            Ok(expected) => found.push(format!(
                "{name}: the compiler says {said:?}, {kept} keeps {:?}",
                expected.trim_end()
            )),
            Err(_) => found.push(format!("{name}: no {kept} (the compiler says {said:?})")),
        }
        let forbids = format!("{FIXTURES}/{name}.forbids");
        let forbidden = match std::fs::read_to_string(root()?.join(&forbids)) {
            Ok(forbidden) => forbidden,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(format!("{forbids}: {error}").into()),
        };
        for text in forbidden.lines().filter(|text| !text.is_empty() && output.contains(text)) {
            found.push(format!("{name}: the compiler says {text:?}, which {forbids} forbids"));
        }
        if found.len() > before {
            logs.push(ran.log);
        }
    }
    Ok((found, logs, fixtures.len()))
}

fn fixtures() -> Fallible<Vec<PathBuf>> {
    let mut fixtures = Vec::new();
    for entry in std::fs::read_dir(root()?.join(FIXTURES))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            fixtures.push(path);
        }
    }
    fixtures.sort();
    Ok(fixtures)
}

fn stem(fixture: &Path) -> Fallible<String> {
    let stem = fixture.file_stem().and_then(|stem| stem.to_str());
    Ok(stem.ok_or_else(|| format!("{} has no name", fixture.display()))?.to_string())
}

/// A crate with a binary per fixture, written under the gates' directory (not in the tree), on the
/// workspace's crates by path and its lock file's versions: its manifest's path.
fn fixture_crate(fixtures: &[PathBuf]) -> Fallible<PathBuf> {
    let root = root()?;
    let dir = state_dir()?.join("refusals");
    std::fs::create_dir_all(&dir)?;
    let path = |path: &Path| format!("{:?}", path.display().to_string());
    let mut manifest = format!(
        "[package]\nname = \"refusals\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\nautobins = false\n\n\
         [dependencies]\nalchemy-domain-test = {{ path = {} }}\nbank-domain = {{ path = {} }}\n\n[workspace]\n",
        path(&root),
        path(&root.join("examples/bank")),
    );
    for fixture in fixtures {
        write!(manifest, "\n[[bin]]\nname = {:?}\npath = {}\n", stem(fixture)?, path(fixture))?;
    }
    std::fs::write(dir.join("Cargo.toml"), manifest)?;
    std::fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
    Ok(dir.join("Cargo.toml"))
}

/// What the compiler said of a fixture: its first error's message line, and that error's first
/// note, if it has one (an empty line ends the error, before any warning after it).
fn said(output: &str) -> String {
    let mut lines = output.lines().skip_while(|line| !is_error(line));
    let Some(error) = lines.next() else {
        return "no error".to_string();
    };
    let note = lines
        .take_while(|line| !line.is_empty())
        .find_map(|line| line.trim_start().strip_prefix("= note: "));
    match note {
        Some(note) => format!("{error}\nnote: {note}"),
        None => error.to_string(),
    }
}

/// A line that starts an error: `error[E0277]: ..` or `error: ..`, but not cargo's last word.
fn is_error(line: &str) -> bool {
    (line.starts_with("error[") || line.starts_with("error: "))
        && !line.starts_with("error: could not compile")
        && !line.starts_with("error: aborting")
}
