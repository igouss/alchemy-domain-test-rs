//! A lock file as text: each model's rules, each with what it keeps of the rule.

use super::super::RuleKind;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// One rule as a lock keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub kind: RuleKind,
    pub kept: Kept,
}

/// What a lock keeps of a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kept {
    /// Its name only: an aggregate's rule no prover reads, or a decision's.
    Name,
    /// What a prover says an aggregate's rule means: solver formulas.
    Meaning(String),
    /// The text a model's own rule is written as.
    Source(String),
}

impl Kept {
    /// Whether the two keep the same rule: a text as written, but for what a formatter changes.
    pub fn same(&self, other: &Kept) -> bool {
        match (self, other) {
            (Kept::Source(one), Kept::Source(other)) => normal(one) == normal(other),
            (one, other) => one == other,
        }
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
# An aggregate's rule is kept as what it means: solver formulas, one per shape of the state.\n\
# A model's own rule is kept as it is written.\n";

/// How the file writes a kind: one word.
pub(super) fn kind_word(kind: RuleKind) -> &'static str {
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

/// Whether a rule of the kind is a model's own, kept as it is written.
pub(super) fn is_written(kind: RuleKind) -> bool {
    matches!(
        kind,
        RuleKind::ModelInvariant | RuleKind::Relation | RuleKind::Eventually | RuleKind::Sometimes
    )
}

/// What the lines under a rule of `kind` keep of it.
fn kept(kind: RuleKind, lines: &[String]) -> Kept {
    match (lines.is_empty(), is_written(kind)) {
        (true, _) => Kept::Name,
        (false, true) => Kept::Source(lines.join("\n")),
        (false, false) => Kept::Meaning(lines.join("\n")),
    }
}

pub(super) fn parse(text: &str) -> Result<Models, String> {
    let mut models = Models::new();
    let mut model: Option<String> = None;
    let mut rule: Option<(String, RuleKind, Vec<String>)> = None;
    for (n, line) in text.lines().enumerate() {
        let at = || format!("line {}", n + 1);
        if let Some((name, kind, mut lines)) = rule.take() {
            if line == "end" {
                let model =
                    model.clone().ok_or_else(|| format!("{}: a rule outside a model", at()))?;
                let entry = Entry { kind, kept: kept(kind, &lines) };
                models.entry(model).or_default().insert(name, entry);
            } else if let Some(rest) = line.strip_prefix("  ") {
                lines.push(rest.to_string());
                rule = Some((name, kind, lines));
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
            rule = Some((name.to_string(), kind, Vec::new()));
        } else {
            return Err(format!("{}: {line:?} is not a line of a lock file", at()));
        }
    }
    if rule.is_some() {
        return Err("the last rule has no `end`".into());
    }
    Ok(models)
}

pub(super) fn render(models: &Models) -> String {
    let mut out = String::from(HEADER);
    out.push_str("version 1\n");
    for (model, rules) in models {
        let _ = writeln!(out, "\nmodel {model}");
        for (name, entry) in rules {
            let _ = writeln!(out, "rule {name} {}", kind_word(entry.kind));
            if let Kept::Meaning(text) | Kept::Source(text) = &entry.kept {
                for line in text.lines() {
                    let _ = writeln!(out, "  {line}");
                }
            }
            out.push_str("end\n");
        }
    }
    out
}

/// The models a lock file keeps: none when it does not exist yet.
pub(super) fn read_lock(file: &Path, exists: bool) -> Result<Models, String> {
    if !exists {
        return Ok(Models::new());
    }
    std::fs::read_to_string(file).map_err(|error| error.to_string()).and_then(|text| parse(&text))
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
                kept: Kept::Meaning("shape 0\n(bvsle #x0 |state.balance|)".into()),
            },
        );
        bank.insert(
            "Bank.Settles".into(),
            Entry {
                kind: RuleKind::Eventually,
                kept: Kept::Source("|world| world.is_empty()".into()),
            },
        );
        bank.insert(
            "Transfer.MoneyIsConserved".into(),
            Entry { kind: RuleKind::DecisionTransition, kept: Kept::Name },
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

    #[test]
    fn a_text_is_the_same_rule_whatever_a_formatter_changes() {
        let written =
            Kept::Source("|world| world.instances(Seat).all(|(_, seat)| seat.free,)".into());
        let reflowed = Kept::Source(
            "|world| world\n    .instances(Seat)\n    .all(|(_, seat)| seat.free)".into(),
        );
        assert!(written.same(&reflowed));
        assert!(!written.same(&Kept::Source(
            "|world| world.instances(Seat).any(|(_, seat)| seat.free)".into()
        )));
    }
}
