//! A lock file as text: each model's rules, each as it is written.

use super::super::RuleKind;
use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::path::Path;

/// One rule as a lock keeps it: its kind and the text it is written as (as upstream's lock keeps
/// each rule).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub kind: RuleKind,
    pub source: String,
}

impl Entry {
    /// Whether the two are written the same, but for what a formatter changes.
    pub(super) fn written_as(&self, other: &Entry) -> bool {
        normal(&self.source) == normal(&other.source)
    }
}

/// A rule's text with what a formatter changes taken out: whitespace and
/// trailing commas outside string/char literals. String, raw string, and char
/// literal contents are preserved verbatim so weakening `"a b"` to `"ab"` is
/// detected.
fn normal(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        let ch = source[i..].chars().next().unwrap_or('\0');
        // Raw string literal: r"...", r#"..."#, br"...", etc.
        let prev_ident = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if !prev_ident
            && (ch == 'r' || (ch == 'b' && bytes.get(i + 1) == Some(&b'r')))
            && let Some(end) = copy_raw_string(source, i, &mut out)
        {
            i = end;
            continue;
        }
        // Standard string literal: "..."
        if ch == '"' {
            i = copy_quoted(source, i, b'"', &mut out);
            continue;
        }
        // Char literal: 'x' or '\x' (do not treat lifetimes like 'a or 'static as char literals)
        if ch == '\''
            && let Some(end) = copy_char_literal(source, i, &mut out)
        {
            i = end;
            continue;
        }
        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }
        if ch == ',' {
            let next = source[i + 1..].chars().find(|c| !c.is_whitespace());
            if matches!(next, Some(')' | ']' | '}')) {
                i += 1;
                continue;
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn copy_quoted(source: &str, start: usize, delim: u8, out: &mut String) -> usize {
    let bytes = source.as_bytes();
    let mut i = start;
    out.push(delim as char);
    i += 1;
    let mut escaped = false;
    while i < bytes.len() {
        let ch = source[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
        if escaped {
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim as char {
            break;
        }
    }
    i
}

fn copy_raw_string(source: &str, start: usize, out: &mut String) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = if bytes.get(start) == Some(&b'b') { start + 2 } else { start + 1 };
    let mut hashes = 0usize;
    while bytes.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    let mut end = bytes.len();
    let mut j = i;
    while j < bytes.len() {
        if bytes[j] == b'"'
            && bytes.len() - (j + 1) >= hashes
            && bytes[j + 1..j + 1 + hashes].iter().all(|&b| b == b'#')
        {
            end = j + 1 + hashes;
            break;
        }
        j += 1;
    }
    out.push_str(&source[start..end]);
    Some(end)
}

fn copy_char_literal(source: &str, start: usize, out: &mut String) -> Option<usize> {
    let rest = &source[start + 1..];
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    let end_offset = if first == '\\' {
        // Scan escape sequence until closing '\'' before whitespace/end
        let mut found = None;
        for (idx, c) in chars {
            if c == '\'' {
                found = Some(idx + 1);
                break;
            }
            if idx > 12 {
                break;
            }
        }
        found?
    } else {
        let (idx, second) = chars.next()?;
        if second != '\'' {
            return None;
        }
        idx + 1
    };
    let end = start + 1 + end_offset;
    out.push_str(&source[start..end]);
    Some(end)
}

pub(super) type Models = BTreeMap<String, BTreeMap<String, Entry>>;

/// The result of reading a lock file from disk without a separate `exists()` check.
pub(super) enum LockFile {
    Missing,
    Present(Models),
}

const HEADER: &str = "# The rules Verify holds these models to. A rule taken out or made to say less fails it.\n\
# Change one on purpose: run the test once with UPDATE_VERIFY_LOCK=1, and commit this file.\n\
# Each rule is kept as it is written.\n";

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
}

impl Reading {
    fn entry(self) -> Result<(String, Entry), Wrong> {
        if self.source.is_empty() {
            return Err(Wrong::NotWritten(self.name));
        }
        Ok((self.name, Entry { kind: self.kind, source: self.source.join("\n") }))
    }
}

enum ParseState {
    BeforeModel,
    InModel(String),
    InRule { model: String, reading: Reading },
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
    /// A rule's line that is not indented or `end`.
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
            Wrong::NotOfARule => f.write_str("expected an indented line or `end`"),
            Wrong::NoKind => f.write_str("expected `rule <name> <kind>`"),
            Wrong::UnknownKind(kind) => write!(f, "no kind of rule is called {kind}"),
            Wrong::NotALine(line) => write!(f, "{line:?} is not a line of a lock file"),
        }
    }
}

pub(super) fn parse(text: &str) -> Result<Models, NotALock> {
    let mut models = Models::new();
    let mut state = ParseState::BeforeModel;
    for (n, line) in text.lines().enumerate() {
        let at = |wrong| NotALock::At { line: n + 1, wrong };
        state = match state {
            ParseState::InRule { model, mut reading } => {
                if line == "end" {
                    let (name, entry) = reading.entry().map_err(at)?;
                    models.entry(model.clone()).or_default().insert(name, entry);
                    ParseState::InModel(model)
                } else if let Some(rest) = line.strip_prefix("  ") {
                    reading.source.push(rest.to_string());
                    ParseState::InRule { model, reading }
                } else {
                    return Err(at(Wrong::NotOfARule));
                }
            }
            other => {
                if line.is_empty() || line.starts_with('#') || line == "version 1" {
                    other
                } else if let Some(name) = line.strip_prefix("model ") {
                    ParseState::InModel(name.to_string())
                } else if let Some(rest) = line.strip_prefix("rule ") {
                    let ParseState::InModel(model) = other else {
                        return Err(at(Wrong::RuleOutsideModel));
                    };
                    let (name, kind) = rest.rsplit_once(' ').ok_or_else(|| at(Wrong::NoKind))?;
                    let kind =
                        kind_of(kind).ok_or_else(|| at(Wrong::UnknownKind(kind.to_string())))?;
                    let reading = Reading { name: name.to_string(), kind, source: Vec::new() };
                    ParseState::InRule { model, reading }
                } else {
                    return Err(at(Wrong::NotALine(line.to_string())));
                }
            }
        };
    }
    if matches!(state, ParseState::InRule { .. }) {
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
            out.push_str("end\n");
        }
    }
    out
}

pub(super) fn read_lock(file: &Path) -> Result<LockFile, NotALock> {
    match std::fs::read_to_string(file) {
        Ok(text) => parse(&text).map(LockFile::Present),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(LockFile::Missing),
        Err(error) => Err(NotALock::Unread(error)),
    }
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
            Entry { kind: RuleKind::Invariant, source: "|account| account.balance >= 0".into() },
        );
        bank.insert(
            "Bank.Settles".into(),
            Entry { kind: RuleKind::Eventually, source: "|world| world\n    .is_empty()".into() },
        );
        let text = render(&models);
        assert_eq!(parse(&text).unwrap(), models);
        let refused = |text: &str| parse(text).map_err(|not_a_lock| not_a_lock.to_string());
        assert_eq!(
            refused("rule A.B invariant\n  x\nend\n"),
            Err("line 1: a rule outside a model".into())
        );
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
        let entry = |source: &str| Entry { kind: RuleKind::Relation, source: source.into() };
        let written = entry("|world| world.instances(Seat).all(|(_, seat)| seat.free,)");
        let reflowed =
            entry("|world| world\n    .instances(Seat)\n    .all(|(_, seat)| seat.free)");
        assert!(written.written_as(&reflowed));
        assert!(
            !written.written_as(&entry("|world| world.instances(Seat).any(|(_, seat)| seat.free)"))
        );
        assert!(!entry(r#""a b""#).written_as(&entry(r#""ab""#)));
        assert!(!entry(r#""a \" b""#).written_as(&entry(r#""a \"b""#)));
        assert!(!entry(r#""a, )""#).written_as(&entry(r#""a )""#)));
        assert!(!entry(r#"r"a b""#).written_as(&entry(r#"r"ab""#)));
        assert!(!entry(r##"r#"a " b"#"##).written_as(&entry(r##"r#"a "b"#"##)));
        assert!(!entry(r##"br#"a b"#"##).written_as(&entry(r##"br#"ab"#"##)));
        assert!(entry(r#"foo_r ( "a b" , )"#).written_as(&entry(r#"foo_r("a b")"#)));
        assert!(entry(r#"bar_b ( "a b" , )"#).written_as(&entry(r#"bar_b("a b")"#)));
        assert!(entry("  ' '  ").written_as(&entry("' '")));
        assert!(!entry("' '").written_as(&entry("'x'")));
        assert!(!entry(r"'\n'").written_as(&entry(r"'\t'")));
        assert!(
            entry("|x: &'a   str| !x.is_empty()").written_as(&entry("|x:&'a str|!x.is_empty()"))
        );
    }
}
