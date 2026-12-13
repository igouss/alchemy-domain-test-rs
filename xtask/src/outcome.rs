//! What a check decided, and how the gate says it: a line per check, each problem under it, and the
//! logs of a check that failed kept where no later run writes, `logs/failed/<tree>-<n>/`.

use crate::process::logs;
use crate::rules::Found;
use crate::{Fallible, say};
use std::path::PathBuf;

/// What a check decided, and what to say of it.
pub(crate) struct Outcome {
    pub(crate) passed: bool,
    pub(crate) detail: String,
    /// Each problem it found, said under its line.
    pub(crate) problems: Found,
    /// The files that say why it failed, kept if it did: its commands' logs, and what they wrote.
    pub(crate) evidence: Vec<PathBuf>,
}

impl Outcome {
    pub(crate) fn of(passed: bool, detail: impl Into<String>) -> Outcome {
        Outcome { passed, detail: detail.into(), problems: Found::new(), evidence: Vec::new() }
    }

    /// Passed when it found nothing; `kind` says what kind of barrier it is.
    pub(crate) fn found(problems: Found, kind: &str) -> Outcome {
        let detail = match problems.len() {
            0 => format!("ok ({kind})"),
            n => format!("{n} found ({kind})"),
        };
        Outcome { passed: problems.is_empty(), detail, problems, evidence: Vec::new() }
    }
}

/// The checks that failed so far, on the tree the run gates; and the directory this run keeps
/// their evidence in, made when the first one with evidence fails.
pub(crate) struct Gate {
    tree: String,
    failed: Vec<String>,
    kept: Option<PathBuf>,
}

impl Gate {
    pub(crate) fn on(tree: String) -> Gate {
        Gate { tree, failed: Vec::new(), kept: None }
    }

    pub(crate) fn failed(&self) -> &[String] {
        &self.failed
    }

    /// Says how the check `name` ended, and where its evidence is kept if it failed. A check that
    /// could not run (its command could not be started, a file it reads is missing) failed.
    pub(crate) fn record(&mut self, name: &str, outcome: Fallible<Outcome>) -> Fallible<()> {
        let mut outcome =
            outcome.unwrap_or_else(|error| Outcome::of(false, format!("could not run: {error}")));
        if !outcome.passed && !outcome.evidence.is_empty() {
            let kept = self.keep(&outcome.evidence);
            let kept = kept.unwrap_or_else(|error| format!("its logs could not be kept: {error}"));
            outcome.detail = format!("{} ({kept})", outcome.detail);
        }
        say(format!("{name}: {}", outcome.detail))?;
        for problem in &outcome.problems {
            say(format!("  {problem}"))?;
        }
        if !outcome.passed {
            self.failed.push(name.to_string());
        }
        Ok(())
    }

    /// Copies `files` into this run's directory of evidence; what the check's line says of them.
    fn keep(&mut self, files: &[PathBuf]) -> Fallible<String> {
        let dir = match &mut self.kept {
            Some(dir) => dir,
            kept @ None => kept.insert(next_dir(&self.tree)?),
        };
        let mut names = Vec::new();
        for file in files {
            let name =
                file.file_name().ok_or_else(|| format!("{} names no file", file.display()))?;
            std::fs::copy(file, dir.join(name))?;
            names.push(name.to_string_lossy().into_owned());
        }
        Ok(format!("kept in {}: {}", dir.display(), names.join(" ")))
    }
}

/// A new directory for the evidence of a failing run on `tree`, `logs/failed/<tree>-<n>`: `n` is
/// one more than that tree's last, so no run's evidence replaces another's.
fn next_dir(tree: &str) -> Fallible<PathBuf> {
    let failed = logs()?.join("failed");
    std::fs::create_dir_all(&failed)?;
    let prefix = format!("{tree}-");
    let mut last = 0_u32;
    for entry in std::fs::read_dir(&failed)? {
        let name = entry?.file_name();
        let number = name.to_str().and_then(|name| name.strip_prefix(&prefix)?.parse().ok());
        last = last.max(number.unwrap_or(0));
    }
    let dir = failed.join(format!("{prefix}{}", last + 1));
    std::fs::create_dir(&dir)?;
    Ok(dir)
}
