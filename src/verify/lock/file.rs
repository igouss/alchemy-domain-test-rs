//! A lock file as text: each model's rules, each as it is written, and what a prover says it
//! means.

use super::super::RuleKind;
use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::path::Path;

/// One rule as a lock keeps it: its kind, the text it is written as (as upstream's lock keeps
/// each rule), and, for an aggregate's rule a prover reads, what it means: solver formulas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub kind: RuleKind,
    pub source: String,
    pub meaning: Option<String>,
}

impl Entry {
    /// Whether the two are written the same, but for what a formatter changes.
    pub(super) fn written_as(&self, other: &Entry) -> bool {
        normal(&self.source) == normal(&other.source)
    }
}

/// A rule's text with what a formatter changes taken out (upstream's `normal`): every space,
/// and a comma before a closing bracket.
fn normal(source: &str) -> String {
    let bare: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = String::with_capacity(bare.len());
    let mut chars = bare.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ',' && chars.peek().is_some_and(|next| matches!(next, ')' | ']' | '}')) {
            continue;
        }
        out.push(c);
    }
    out
}

pub(super) type Models = BTreeMap<String, BTreeMap<String, Entry>>;

const HEADER: &str = "# The rules Verify holds these models to. A rule taken out or made to say less fails it.\n\
# Change one on purpose: run the test once with UPDATE_VERIFY_LOCK=1, and commit this file.\n\
# Each rule is kept as it is written. One a prover reads is kept as what it means too, under\n\
# `means`: solver formulas, one per shape of the state.\n";

pub(super) fn kind_word(kind: RuleKind) -> &'static str {
    match kind {
        RuleKind::Invariant => "invariant",
        RuleKind::Transition => "transition",
        RuleKind::DecisionTransition => "decision-transition",
        RuleKind::ModelInvariant => "model-invariant",
        RuleKind::Relation => "relation",
        RuleKind::Eventually => "eventually",
        RuleKind::Sometimes => "sometimes",
        RuleKind::Settles => "settles",
        RuleKind::ComesToRest => "comes-to-rest",
        RuleKind::DefinesEveryCommand => "defines-every-command",
        RuleKind::AnswersEveryCall => "answers-every-call",
        RuleKind::NoSagaDies => "no-saga-dies",
        RuleKind::NeverDies => "never-dies",
        RuleKind::SystemNeverDies => "system-never-dies",
        RuleKind::Conforms => "conforms",
        RuleKind::ReferenceNeverDies => "reference-never-dies",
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

struct Reading {
    name: String,
    kind: RuleKind,
    source: Vec<String>,
    meaning: Option<Vec<String>>,
}

impl Reading {
    fn entry(self) -> Result<(String, Entry), Wrong> {
        if self.source.is_empty() {
            return Err(Wrong::NotWritten(self.name));
        }
        let meaning = self.meaning.map(|lines| lines.join("\n"));
        Ok((self.name, Entry { kind: self.kind, source: self.source.join("\n"), meaning }))
    }
}

/// Why a file is not a lock file: it cannot be read, a line of it is wrong, or its last rule
/// does not end.
#[derive(Debug)]
pub(super) enum NotALock {
    Unread(std::io::Error),
    At { line: usize, wrong: Wrong },
    Unended,
}

/// What is wrong with a line of a lock file.
#[derive(Debug)]
pub(super) enum Wrong {
    RuleOutsideModel,
    /// The rule, by its name, has no text.
    NotWritten(String),
    /// A rule's line that is not indented, `means` or `end`.
    NotOfARule,
    NoKind,
    UnknownKind(String),
    NotALine(String),
}

impl fmt::Display for NotALock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotALock::Unread(error) => error.fmt(f),
            NotALock::At { line, wrong } => write!(f, "line {line}: {wrong}"),
            NotALock::Unended => f.write_str("the last rule has no `end`"),
        }
    }
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Wrong::RuleOutsideModel => f.write_str("a rule outside a model"),
            Wrong::NotWritten(name) => write!(f, "{name} is not written"),
            Wrong::NotOfARule => f.write_str("expected an indented line, `means` or `end`"),
            Wrong::NoKind => f.write_str("expected `rule <name> <kind>`"),
            Wrong::UnknownKind(kind) => write!(f, "no kind of rule is called {kind}"),
            Wrong::NotALine(line) => write!(f, "{line:?} is not a line of a lock file"),
        }
    }
}

pub(super) fn parse(text: &str) -> Result<Models, NotALock> {
    let mut models = Models::new();
    let mut model: Option<String> = None;
    let mut rule: Option<Reading> = None;
    for (n, line) in text.lines().enumerate() {
        let at = |wrong| NotALock::At { line: n + 1, wrong };
        if let Some(mut reading) = rule.take() {
            if line == "end" {
                let model = model.clone().ok_or_else(|| at(Wrong::RuleOutsideModel))?;
                let (name, entry) = reading.entry().map_err(at)?;
                models.entry(model).or_default().insert(name, entry);
                continue;
            }
            if line == "means" && reading.meaning.is_none() {
                reading.meaning = Some(Vec::new());
            } else if let Some(rest) = line.strip_prefix("  ") {
                reading.meaning.as_mut().unwrap_or(&mut reading.source).push(rest.to_string());
            } else {
                return Err(at(Wrong::NotOfARule));
            }
            rule = Some(reading);
            continue;
        }
        if line.is_empty() || line.starts_with('#') || line == "version 1" {
            continue;
        }
        if let Some(name) = line.strip_prefix("model ") {
            model = Some(name.to_string());
        } else if let Some(rest) = line.strip_prefix("rule ") {
            let (name, kind) = rest.rsplit_once(' ').ok_or_else(|| at(Wrong::NoKind))?;
            let kind = kind_of(kind).ok_or_else(|| at(Wrong::UnknownKind(kind.to_string())))?;
            let name = name.to_string();
            rule = Some(Reading { name, kind, source: Vec::new(), meaning: None });
        } else {
            return Err(at(Wrong::NotALine(line.to_string())));
        }
    }
    if rule.is_some() {
        return Err(NotALock::Unended);
    }
    Ok(models)
}

pub(super) fn render(models: &Models) -> String {
    let mut out = String::from(HEADER);
    out.push_str("version 1\n");
    let indented = |out: &mut String, text: &str| {
        for line in text.lines() {
            let _ = writeln!(out, "  {line}");
        }
    };
    for (model, rules) in models {
        let _ = writeln!(out, "\nmodel {model}");
        for (name, entry) in rules {
            let _ = writeln!(out, "rule {name} {}", kind_word(entry.kind));
            indented(&mut out, &entry.source);
            if let Some(meaning) = &entry.meaning {
                out.push_str("means\n");
                indented(&mut out, meaning);
            }
            out.push_str("end\n");
        }
    }
    out
}

pub(super) fn read_lock(file: &Path, exists: bool) -> Result<Models, NotALock> {
    if !exists {
        return Ok(Models::new());
    }
    std::fs::read_to_string(file).map_err(NotALock::Unread).and_then(|text| parse(&text))
}

pub(super) fn write(file: &Path, text: &str) -> std::io::Result<()> {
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
        let bank = models.entry("Bank".into()).or_default();
        bank.insert(
            "Account.NeverOverdrawn".into(),
            Entry {
                kind: RuleKind::Invariant,
                source: "|account| account.balance >= 0".into(),
                meaning: Some("shape 0\n(bvsle #x0 |state.balance|)".into()),
            },
        );
        bank.insert(
            "Bank.Settles".into(),
            Entry {
                kind: RuleKind::Eventually,
                source: "|world| world\n    .is_empty()".into(),
                meaning: None,
            },
        );
        let text = render(&models);
        assert_eq!(parse(&text).unwrap(), models);
        let refused = |text: &str| parse(text).map_err(|not_a_lock| not_a_lock.to_string());
        assert_eq!(
            refused("model Bank\nrule A.B invariant\n  x\n"),
            Err("the last rule has no `end`".into())
        );
        assert_eq!(
            refused("model Bank\nrule A.B invariant\nend\n"),
            Err("line 3: A.B is not written".into())
        );
        assert_eq!(
            refused("nonsense"),
            Err("line 1: \"nonsense\" is not a line of a lock file".into())
        );
    }

    #[test]
    fn a_text_is_the_same_rule_whatever_a_formatter_changes() {
        let entry =
            |source: &str| Entry { kind: RuleKind::Relation, source: source.into(), meaning: None };
        let written = entry("|world| world.instances(Seat).all(|(_, seat)| seat.free,)");
        let reflowed =
            entry("|world| world\n    .instances(Seat)\n    .all(|(_, seat)| seat.free)");
        assert!(written.written_as(&reflowed));
        assert!(
            !written.written_as(&entry("|world| world.instances(Seat).any(|(_, seat)| seat.free)"))
        );
    }
}
