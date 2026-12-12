//! Lock files: the rules a model is held to, kept as written, so that none is
//! taken out or made to say less without it showing (upstream's `lock`).
//!
//! Upstream keeps each rule's source text, and asks the solver about an
//! aggregate's invariant whose text changed. Every rule is kept as it is
//! written here too ([`rule!`](crate::rule)), and one whose text changed, but
//! for what a formatter changes, fails. Rust cannot run old source again, so
//! an aggregate's invariant or transition a prover reads is kept as what it
//! *means* too: the formulas the prover gives ([`Prover::meanings`]), which it
//! reads back to ask whether the rules now allow a state the locked one
//! refuses. A rewrite that means the same is kept; one that means less fails.

mod file;

use super::prover::{Comparison, Prover};
use super::{Meaning, RuleId, RuleKind};
use crate::model::ModelDef;
use file::{Entry, kind_word, read_lock, render, write};
use std::collections::BTreeMap;
use std::path::Path;

/// What a lock does with the file.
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
    /// `Ci` under `CI`, `Update` with `UPDATE_VERIFY_LOCK=1`, else `Check`.
    #[must_use]
    pub fn from_env() -> LockMode {
        let value = |name: &str| std::env::var(name).ok();
        LockMode::from_values(value("CI").as_deref(), value("UPDATE_VERIFY_LOCK").as_deref())
    }

    /// The mode the values of `CI` and `UPDATE_VERIFY_LOCK` pick: `Ci` when `ci` is on,
    /// else `Update` when `update` is on, else `Check`. A value is on unless it is unset,
    /// empty, `0` or `false` (in any case, spaces around it ignored).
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

/// A rule a prover reads.
struct Reader<'a> {
    prover: &'a dyn Prover,
    rule: &'static str,
    meaning: String,
}

/// Each rule a prover reads, by the name a report gives it (the text the
/// file keys it by), and each one a prover cannot read, with why: that one
/// is kept as it is written only.
fn readings(
    provers: &[Box<dyn Prover>],
) -> (BTreeMap<String, Reader<'_>>, BTreeMap<String, String>) {
    let mut read = BTreeMap::new();
    let mut unread = BTreeMap::new();
    for prover in provers {
        for (rule, meaning) in prover.meanings() {
            let name = RuleId::new(prover.aggregate(), rule).to_string();
            match meaning {
                Meaning::Read(meaning) => {
                    read.insert(name, Reader { prover: &**prover, rule, meaning });
                }
                Meaning::Unread(reason) => {
                    unread.insert(name, reason);
                }
            }
        }
    }
    (read, unread)
}

/// One rule held against its entry in the file.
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
        reader: Option<&Reader<'_>>,
        unread: Option<&str>,
    ) -> Option<String> {
        let Held { name, short, update } = *self;
        let mut relock = || {
            next.insert(name.to_string(), current.clone());
        };
        let fallen = if entry.kind == current.kind {
            match (&entry.meaning, reader) {
                (Some(locked), Some(reader)) if *locked == reader.meaning => {
                    if !entry.written_as(current) {
                        relock();
                    }
                    return None;
                }
                (Some(locked), Some(reader)) => match reader.prover.compare(reader.rule, locked) {
                    Comparison::Kept => {
                        relock();
                        return None;
                    }
                    Comparison::Weaker { state } => format!(
                        "{name} says less than the rule locked in {short}: {state} passes it now, and the locked rule refuses it"
                    ),
                    Comparison::Unknown(reason) => format!(
                        "{name} changed, and is not known to say as much as the rule locked in {short}: {reason}"
                    ),
                },
                (Some(_), None) => match unread {
                    Some(reason) => format!(
                        "{name} is locked in {short} with what it means, and the prover cannot read it now: {reason}"
                    ),
                    None => format!(
                        "{name} is locked in {short} with what it means, and no prover reads it now: give Verify the aggregate's prover to compare it"
                    ),
                },
                (None, reader) if entry.written_as(current) => {
                    // Read by a prover now, it gains what it means.
                    if reader.is_some() {
                        relock();
                    }
                    return None;
                }
                (None, reader) => changed(name, short, current.kind, reader.is_some(), unread),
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

/// Why a rule whose text changed, and whose lock keeps no meaning of it, fails: nothing
/// compares the two.
fn changed(name: &str, short: &str, kind: RuleKind, read: bool, unread: Option<&str>) -> String {
    let why = match (kind, read, unread) {
        (RuleKind::Invariant | RuleKind::Transition, true, _) => {
            "no prover read it when it was locked".to_string()
        }
        (RuleKind::Invariant | RuleKind::Transition, false, Some(reason)) => {
            format!("the prover cannot read it: {reason}")
        }
        (RuleKind::Invariant | RuleKind::Transition, false, None) => {
            "no prover reads it: give Verify the aggregate's prover to compare it".to_string()
        }
        _ => {
            return format!(
                "{name} changed from the rule locked in {short}: only an invariant or a transition of an aggregate is compared with the one it was"
            );
        }
    };
    format!("{name} changed from the rule locked in {short}, and only its text is locked, as {why}")
}

/// What holding the rules against a lock file came to.
pub(super) struct Locked {
    /// Why the check fails.
    pub reasons: Vec<String>,
    /// With `Update`: what no longer held, and was locked again as it is.
    pub relocked: Vec<String>,
    /// The rules a prover cannot read, kept as they are written only: each with why.
    pub unread: Vec<String>,
}

/// Hold the rules as they are against the ones the file keeps, and say each
/// way they fall short; write the file unless under CI.
pub(super) fn locking(
    file: &Path,
    mode: LockMode,
    model: &ModelDef,
    provers: &[Box<dyn Prover>],
) -> Locked {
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
                unread: Vec::new(),
            };
        }
    };
    let update = mode == LockMode::Update;
    let ci = mode == LockMode::Ci;
    let (read, unread) = readings(provers);
    let now = entries_now(model, &read);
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
        if let Some(line) = held.compare(
            entry,
            current,
            &mut next,
            read.get(name),
            unread.get(name).map(String::as_str),
        ) {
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
    Locked {
        reasons,
        relocked: if update { fallen } else { Vec::new() },
        unread: unread.into_iter().map(|(name, reason)| format!("{name}: {reason}")).collect(),
    }
}

/// Each rule as it is now, by the name the file keys it by: as it is written, and with what it
/// means when a prover reads it.
fn entries_now(model: &ModelDef, read: &BTreeMap<String, Reader<'_>>) -> BTreeMap<String, Entry> {
    (model.written())
        .map(|(id, kind, source)| {
            let name = id.to_string();
            let meaning = read.get(&name).map(|reader| reader.meaning.clone());
            (name, Entry { kind, source: source.to_string(), meaning })
        })
        .collect()
}
