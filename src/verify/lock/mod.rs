//! Lock files: the rules a model is held to, kept as written, so that none is
//! taken out or made to say less without it showing (upstream's `lock`).
//!
//! Every rule is kept as it is written ([`rule!`](crate::rule)), and one whose
//! text changed, other than what a formatter changes, fails until relocked with
//! `UPDATE_VERIFY_LOCK=1`.

mod file;

use crate::model::ModelDef;
use file::{Entry, LockFile, kind_word, read_lock, render, write};
use std::collections::BTreeMap;
use std::path::Path;

/// What a lock does with the file. See [`Verify`'s example](crate::Verify#examples).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LockMode {
    /// Fail on a rule taken out or made weaker; add new rules, and keep a
    /// changed rule that says as much, to the file.
    #[default]
    Check,
    /// Lock every rule as it is now, and report what no longer holds (`relocked`).
    Update,
    /// Never write: a rule the file does not have fails too.
    Ci,
}

impl LockMode {
    /// `Ci` under `CI`, `Update` with `UPDATE_VERIFY_LOCK=1`, else `Check`. A
    /// variable is on unless it is unset, empty, `0` or `false` (in any case).
    #[must_use]
    pub fn from_env() -> LockMode {
        let value = |name: &str| std::env::var(name).ok();
        LockMode::from_values(value("CI").as_deref(), value("UPDATE_VERIFY_LOCK").as_deref())
    }

    pub(crate) fn from_values(ci: Option<&str>, update: Option<&str>) -> LockMode {
        let on = |value: Option<&str>| {
            value.is_some_and(|value| {
                let value = value.trim().to_ascii_lowercase();
                !value.is_empty() && value != "0" && value != "false"
            })
        };
        if on(ci) {
            LockMode::Ci
        } else if on(update) {
            LockMode::Update
        } else {
            LockMode::Check
        }
    }
}

/// How the rule as it is falls short of its locked entry, if it does.
fn compare_entry(name: &str, short: &str, entry: &Entry, current: &Entry) -> Option<String> {
    if entry.kind == current.kind {
        if entry.written_as(current) {
            None
        } else {
            Some(format!("{name} changed from the rule locked in {short}: only its text is locked"))
        }
    } else {
        Some(format!(
            "{name} is locked in {short} as a {}, and is a {} now",
            kind_word(entry.kind),
            kind_word(current.kind)
        ))
    }
}

pub(super) struct Locked {
    /// Why the check fails.
    pub reasons: Vec<String>,
    /// With `Update`: what no longer held, and was locked again as it is.
    pub relocked: Vec<String>,
}

const UPDATE_HINT: &str = "to change a rule on purpose, run the test once with UPDATE_VERIFY_LOCK=1: it locks each rule as it is written, and says which";

/// Hold the rules as they are against the ones the file keeps, and say each
/// way they fall short; write the file unless under CI.
pub(super) fn locking(file: &Path, mode: LockMode, model: &ModelDef) -> Locked {
    let short = file
        .file_name()
        .map_or_else(|| file.display().to_string(), |name| name.to_string_lossy().into_owned());
    let (mut models, existed) = match read_lock(file) {
        Ok(LockFile::Present(models)) => (models, true),
        Ok(LockFile::Missing) => (BTreeMap::new(), false),
        Err(error) => {
            return Locked {
                reasons: vec![format!("{} is not a lock file: {error}", file.display())],
                relocked: Vec::new(),
            };
        }
    };
    let mut now = entries_now(model);
    let kept = models.remove(model.name.as_str()).unwrap_or_default();
    let mut fallen: Vec<String> = Vec::new();
    let mut next: BTreeMap<String, Entry> = BTreeMap::new();
    let mut changed = false;

    for (name, entry) in kept {
        let Some(current) = now.remove(&name) else {
            fallen.push(format!(
                "{name} is locked in {short}, and is no longer a rule of {}",
                model.name
            ));
            match mode {
                LockMode::Update => changed = true,
                LockMode::Check | LockMode::Ci => {
                    next.insert(name, entry);
                }
            }
            continue;
        };
        if let Some(line) = compare_entry(&name, &short, &entry, &current) {
            fallen.push(line);
            match mode {
                LockMode::Update => {
                    next.insert(name, current);
                    changed = true;
                }
                LockMode::Check | LockMode::Ci => {
                    next.insert(name, entry);
                }
            }
        } else {
            next.insert(name, entry);
        }
    }

    let (mut reasons, relocked) = match mode {
        LockMode::Ci => {
            let mut reasons = fallen;
            reasons.extend(now.into_keys().map(|name| {
                format!(
                    "{name} is not in {short}: run the test outside CI, and commit the file it writes"
                )
            }));
            return Locked { reasons, relocked: Vec::new() };
        }
        LockMode::Check => {
            if !now.is_empty() {
                changed = true;
                next.extend(now);
            }
            let mut reasons = fallen;
            if !reasons.is_empty() {
                reasons.push(UPDATE_HINT.to_string());
            }
            (reasons, Vec::new())
        }
        LockMode::Update => {
            if !now.is_empty() {
                changed = true;
                next.extend(now);
            }
            (Vec::new(), fallen)
        }
    };

    if changed || !existed {
        models.insert(model.name.to_string(), next);
        if let Err(error) = write(file, &render(&models)) {
            reasons.push(format!("{} could not be written: {error}", file.display()));
        }
    }
    Locked { reasons, relocked }
}

fn entries_now(model: &ModelDef) -> BTreeMap<String, Entry> {
    (model.written())
        .map(|(id, kind, source)| (id.to_string(), Entry { kind, source: source.to_string() }))
        .collect()
}
