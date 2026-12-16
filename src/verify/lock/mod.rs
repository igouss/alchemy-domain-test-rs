//! Lock files: the rules a model is held to, kept as written, so that none is
//! taken out or made to say less without it showing (upstream's `lock`).
//!
//! Every rule is kept as it is written ([`rule!`](crate::rule)), and one whose
//! text changed, other than what a formatter changes, fails until relocked with
//! `UPDATE_VERIFY_LOCK=1`.

mod file;

use super::RuleKind;
use crate::model::ModelDef;
use file::{Entry, kind_word, read_lock, render, write};
use std::collections::BTreeMap;
use std::path::Path;

/// What a lock does with the file. See [`Verify`'s example](crate::Verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockMode {
    /// Fail on a rule taken out or made weaker; add new rules, and keep a
    /// changed rule that says as much, to the file.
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

struct Held<'a> {
    name: &'a str,
    short: &'a str,
    update: bool,
}

impl Held<'_> {
    /// How the rule as it is falls short of the entry, if it does; `next` gets what the file keeps.
    fn compare(
        &self,
        entry: &Entry,
        current: &Entry,
        next: &mut BTreeMap<String, Entry>,
    ) -> Option<String> {
        let Held { name, short, update } = *self;
        let mut relock = || {
            next.insert(name.to_string(), current.clone());
        };
        let fallen = if entry.kind == current.kind {
            if entry.meaning.is_some() {
                format!(
                    "{name} is locked in {short} with a prover meaning, and only text locks are supported now"
                )
            } else if entry.written_as(current) {
                return None;
            } else {
                changed(name, short, current.kind)
            }
        } else {
            format!(
                "{name} is locked in {short} as a {}, and is a {} now",
                kind_word(entry.kind),
                kind_word(current.kind)
            )
        };
        if update {
            relock();
        }
        Some(fallen)
    }
}

/// Why a rule whose text changed fails.
fn changed(name: &str, short: &str, kind: RuleKind) -> String {
    match kind {
        RuleKind::Invariant | RuleKind::Transition => {
            format!("{name} changed from the rule locked in {short}, and only its text is locked")
        }
        _ => format!("{name} changed from the rule locked in {short}: only its text is locked"),
    }
}

pub(super) struct Locked {
    /// Why the check fails.
    pub reasons: Vec<String>,
    /// With `Update`: what no longer held, and was locked again as it is.
    pub relocked: Vec<String>,
}

/// Hold the rules as they are against the ones the file keeps, and say each
/// way they fall short; write the file unless under CI.
pub(super) fn locking(file: &Path, mode: LockMode, model: &ModelDef) -> Locked {
    let short = file
        .file_name()
        .map_or_else(|| file.display().to_string(), |name| name.to_string_lossy().into_owned());
    let exists = file.exists();
    let mut models = match read_lock(file, exists) {
        Ok(models) => models,
        Err(error) => {
            return Locked {
                reasons: vec![format!("{} is not a lock file: {error}", file.display())],
                relocked: Vec::new(),
            };
        }
    };
    let update = mode == LockMode::Update;
    let ci = mode == LockMode::Ci;
    let now = entries_now(model);
    let kept = models.remove(&model.name).unwrap_or_default();
    let mut fallen: Vec<String> = Vec::new();
    let mut reasons: Vec<String> = Vec::new();
    let mut next: BTreeMap<String, Entry> = BTreeMap::new();
    for (name, entry) in &kept {
        let Some(current) = now.get(name) else {
            if !update {
                next.insert(name.clone(), entry.clone());
            }
            fallen.push(format!(
                "{name} is locked in {short}, and is no longer a rule of {}",
                model.name
            ));
            continue;
        };
        next.insert(name.clone(), entry.clone());
        let held = Held { name, short: &short, update };
        if let Some(line) = held.compare(entry, current, &mut next) {
            fallen.push(line);
        }
    }
    if !update {
        reasons.extend(fallen.iter().cloned());
    }
    let added: Vec<(&String, &Entry)> =
        now.iter().filter(|(name, _)| !kept.contains_key(*name)).collect();
    if ci {
        reasons.extend(added.iter().map(|(name, _)| {
            format!(
                "{name} is not in {short}: run the test outside CI, and commit the file it writes"
            )
        }));
    } else {
        for (name, entry) in &added {
            next.insert((*name).clone(), (*entry).clone());
        }
    }
    if !reasons.is_empty() && !ci {
        reasons.push(
            "to change a rule on purpose, run the test once with UPDATE_VERIFY_LOCK=1: it locks each rule as it is written, and says which"
                .to_string(),
        );
    }
    let changed = next != kept;
    if !ci && (changed || !exists) {
        models.insert(model.name.clone(), next);
        if let Err(error) = write(file, &render(&models)) {
            reasons.push(format!("{} could not be written: {error}", file.display()));
        }
    }
    Locked { reasons, relocked: if update { fallen } else { Vec::new() } }
}

fn entries_now(model: &ModelDef) -> BTreeMap<String, Entry> {
    (model.written())
        .map(|(id, kind, source)| {
            (id.to_string(), Entry { kind, source: source.to_string(), meaning: None })
        })
        .collect()
}
