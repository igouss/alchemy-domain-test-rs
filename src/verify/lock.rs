//! Lock files: the rules a model is held to, kept as written, so that none is
//! taken out or made to say less without it showing (upstream's `lock`).
//!
//! Upstream keeps each rule's source text, and asks the solver about a rule
//! whose text changed. Rust cannot run old source again, so an aggregate's
//! invariant or transition is kept as what it *means*: the formulas a prover
//! gives ([`Prover::meanings`]), which it reads back to ask whether the rules
//! now allow a state the locked one refuses. A rewrite that means the same is
//! kept; one that means less fails. A rule no prover reads (a model's rule,
//! or an aggregate's without a prover) is kept by name only: taking it out
//! fails, changing it does not show.

use super::prover::{Comparison, Prover};
use super::{Meaning, Rule, RuleId, RuleKind};
use std::collections::BTreeMap;
use std::fmt::Write as _;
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
        let on = |name: &str| {
            std::env::var(name).is_ok_and(|value| {
                let value = value.trim().to_ascii_lowercase();
                !value.is_empty() && value != "0" && value != "false"
            })
        };
        if on("CI") {
            LockMode::Ci
        } else if on("UPDATE_VERIFY_LOCK") {
            LockMode::Update
        } else {
            LockMode::Check
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    kind: RuleKind,
    /// What a prover says it means; `None` for a rule kept by name only.
    meaning: Option<String>,
}

type Models = BTreeMap<String, BTreeMap<String, Entry>>;

const HEADER: &str = "# The rules Verify holds these models to. A rule taken out or made to say less fails it.\n\
# Change one on purpose: run the test once with UPDATE_VERIFY_LOCK=1, and commit this file.\n\
# An aggregate's rule is kept as what it means: solver formulas, one per shape of the state.\n";

/// How the file writes a kind: one word.
fn kind_word(kind: RuleKind) -> &'static str {
    match kind {
        RuleKind::Invariant => "invariant",
        RuleKind::Transition => "transition",
        RuleKind::DecisionTransition => "decision-transition",
        RuleKind::ModelInvariant => "model-invariant",
        RuleKind::Relation => "relation",
        RuleKind::Eventually => "eventually",
        RuleKind::Sometimes => "sometimes",
    }
}

fn kind_of(word: &str) -> Option<RuleKind> {
    [
        RuleKind::Invariant,
        RuleKind::Transition,
        RuleKind::DecisionTransition,
        RuleKind::ModelInvariant,
        RuleKind::Relation,
        RuleKind::Eventually,
        RuleKind::Sometimes,
    ]
    .into_iter()
    .find(|kind| kind_word(*kind) == word)
}

fn parse(text: &str) -> Result<Models, String> {
    let mut models = Models::new();
    let mut model: Option<String> = None;
    let mut rule: Option<(String, Entry, Vec<String>)> = None;
    for (n, line) in text.lines().enumerate() {
        let at = || format!("line {}", n + 1);
        if let Some((name, mut entry, lines)) = rule.take() {
            if line == "end" {
                if !lines.is_empty() {
                    entry.meaning = Some(lines.join("\n"));
                }
                let model = model
                    .clone()
                    .ok_or_else(|| format!("{}: a rule outside a model", at()))?;
                models.entry(model).or_default().insert(name, entry);
            } else if let Some(rest) = line.strip_prefix("  ") {
                let mut lines = lines;
                lines.push(rest.to_string());
                rule = Some((name, entry, lines));
            } else {
                return Err(format!("{}: expected an indented line or `end`", at()));
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') || line == "version 1" {
            continue;
        }
        if let Some(name) = line.strip_prefix("model ") {
            model = Some(name.to_string());
        } else if let Some(rest) = line.strip_prefix("rule ") {
            let (name, kind) = rest
                .rsplit_once(' ')
                .ok_or_else(|| format!("{}: expected `rule <name> <kind>`", at()))?;
            let kind = kind_of(kind)
                .ok_or_else(|| format!("{}: no kind of rule is called {kind}", at()))?;
            rule = Some((
                name.to_string(),
                Entry {
                    kind,
                    meaning: None,
                },
                Vec::new(),
            ));
        } else {
            return Err(format!("{}: {line:?} is not a line of a lock file", at()));
        }
    }
    if rule.is_some() {
        return Err("the last rule has no `end`".into());
    }
    Ok(models)
}

fn render(models: &Models) -> String {
    let mut out = String::from(HEADER);
    out.push_str("version 1\n");
    for (model, rules) in models {
        let _ = writeln!(out, "\nmodel {model}");
        for (name, entry) in rules {
            let _ = writeln!(out, "rule {name} {}", kind_word(entry.kind));
            if let Some(meaning) = &entry.meaning {
                for line in meaning.lines() {
                    let _ = writeln!(out, "  {line}");
                }
            }
            out.push_str("end\n");
        }
    }
    out
}

/// A rule a prover reads.
struct Reader<'a> {
    prover: &'a dyn Prover,
    rule: &'static str,
    meaning: String,
}

/// Each rule a prover reads, by the name a report gives it (the text the
/// file keys it by), and each one a prover cannot read, with why: that one
/// is kept by name only.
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
                    read.insert(
                        name,
                        Reader {
                            prover: &**prover,
                            rule,
                            meaning,
                        },
                    );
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
        unread: Option<&String>,
    ) -> Option<String> {
        let Held {
            name,
            short,
            update,
        } = *self;
        match (&entry.meaning, &current.meaning) {
            (locked, now) if locked == now && entry.kind == current.kind => None,
            // A rule kept by name only, now read by a prover: it gains its meaning.
            (None, Some(_)) => {
                next.insert(name.to_string(), current.clone());
                None
            }
            (Some(_), None) => {
                if update {
                    next.insert(name.to_string(), current.clone());
                }
                Some(match unread {
                    Some(reason) => format!(
                        "{name} is locked in {short} with what it means, and the prover cannot read it now: {reason}"
                    ),
                    None => format!(
                        "{name} is locked in {short} with what it means, and no prover reads it now: give Verify the aggregate's prover to compare it"
                    ),
                })
            }
            (Some(locked), Some(_)) => {
                let compared = reader.map_or_else(
                    || Comparison::Unknown("no prover reads it".into()),
                    |reader| reader.prover.compare(reader.rule, locked),
                );
                if compared == Comparison::Kept || update {
                    next.insert(name.to_string(), current.clone());
                }
                match compared {
                    Comparison::Kept => None,
                    Comparison::Weaker { state } => Some(format!(
                        "{name} says less than the rule locked in {short}: {state} passes it now, and the locked rule refuses it"
                    )),
                    Comparison::Unknown(reason) => Some(format!(
                        "{name} changed, and is not known to say as much as the rule locked in {short}: {reason}"
                    )),
                }
            }
            (None, None) => {
                if update {
                    next.insert(name.to_string(), current.clone());
                }
                Some(format!(
                    "{name} is locked in {short} as a {}, and is a {} now",
                    kind_word(entry.kind),
                    kind_word(current.kind)
                ))
            }
        }
    }
}

/// What holding the rules against a lock file came to.
pub(super) struct Locked {
    /// Why the check fails.
    pub reasons: Vec<String>,
    /// With `Update`: what no longer held, and was locked again as it is.
    pub relocked: Vec<String>,
    /// The rules a prover cannot read, kept by name only: each with why.
    pub unread: Vec<String>,
}

/// Hold the rules as they are against the ones the file keeps, and say each
/// way they fall short; write the file unless under CI.
pub(super) fn locking(
    file: &Path,
    mode: LockMode,
    model: &str,
    rules: &[Rule],
    provers: &[Box<dyn Prover>],
) -> Locked {
    let short = file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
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
    let now = entries_now(rules, &read);
    let kept = models.remove(model).unwrap_or_default();
    let mut fallen: Vec<String> = Vec::new();
    let mut reasons: Vec<String> = Vec::new();
    let mut next: BTreeMap<String, Entry> = BTreeMap::new();
    for (name, entry) in &kept {
        let Some(current) = now.get(name) else {
            if !update {
                next.insert(name.clone(), entry.clone());
            }
            fallen.push(format!(
                "{name} is locked in {short}, and is no longer a rule of {model}"
            ));
            continue;
        };
        next.insert(name.clone(), entry.clone());
        let held = Held {
            name,
            short: &short,
            update,
        };
        if let Some(line) =
            held.compare(entry, current, &mut next, read.get(name), unread.get(name))
        {
            fallen.push(line);
        }
    }
    if !update {
        reasons.extend(fallen.iter().cloned());
    }
    let added: Vec<(&String, &Entry)> = now
        .iter()
        .filter(|(name, _)| !kept.contains_key(*name))
        .collect();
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
        models.insert(model.to_string(), next);
        if let Err(error) = write(file, &render(&models)) {
            reasons.push(format!("{} could not be written: {error}", file.display()));
        }
    }
    Locked {
        reasons,
        relocked: if update { fallen } else { Vec::new() },
        unread: unread
            .into_iter()
            .map(|(name, reason)| format!("{name}: {reason}"))
            .collect(),
    }
}

/// The models a lock file keeps: none when it does not exist yet.
fn read_lock(file: &Path, exists: bool) -> Result<Models, String> {
    if !exists {
        return Ok(Models::new());
    }
    std::fs::read_to_string(file)
        .map_err(|error| error.to_string())
        .and_then(|text| parse(&text))
}

/// Each rule as it is now, by the name the file keys it by: an aggregate's,
/// with what it means when a prover reads it.
fn entries_now(rules: &[Rule], read: &BTreeMap<String, Reader<'_>>) -> BTreeMap<String, Entry> {
    rules
        .iter()
        .map(|rule| {
            let name = rule.id.to_string();
            let meaning = matches!(rule.kind, RuleKind::Invariant | RuleKind::Transition)
                .then(|| read.get(&name).map(|reader| reader.meaning.clone()))
                .flatten();
            (
                name,
                Entry {
                    kind: rule.kind,
                    meaning,
                },
            )
        })
        .collect()
}

fn write(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_file_reads_back_what_it_wrote() {
        let mut models = Models::new();
        models.entry("Bank".into()).or_default().insert(
            "Account.NeverOverdrawn".into(),
            Entry {
                kind: RuleKind::Invariant,
                meaning: Some("shape 0\n(bvsle #x0 |state.balance|)".into()),
            },
        );
        models.entry("Bank".into()).or_default().insert(
            "Bank.Settles".into(),
            Entry {
                kind: RuleKind::Eventually,
                meaning: None,
            },
        );
        models.entry("Bank".into()).or_default().insert(
            "Bank.AnOwnerHoldsTheirAccount".into(),
            Entry {
                kind: RuleKind::Relation,
                meaning: None,
            },
        );
        let text = render(&models);
        assert_eq!(parse(&text).unwrap(), models);
        assert_eq!(
            parse("model Bank\nrule A.B invariant\n  x\n"),
            Err("the last rule has no `end`".into())
        );
        assert_eq!(
            parse("nonsense"),
            Err("line 1: \"nonsense\" is not a line of a lock file".into())
        );
    }
}
