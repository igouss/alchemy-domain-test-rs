//! The copies the guides keep by hand, each held to what it copies: README.md's example to the
//! crate doc's, and each number or version a guide repeats to the file that pins it.

use crate::expected::{self, Expected};
use crate::gates::RUST_VERSION;
use crate::rules::{Found, text_at};
use crate::{Fallible, root};

/// Where the example is written twice: README.md, and the crate doc, `src/lib.rs`'s `//!` lines.
const README: &str = "README.md";
const CRATE_DOC: &str = "src/lib.rs";

const EXAMPLE: &str = "```rust test_harness";

const UPSTREAM: &str = "conformance/upstream.toml";
const CI: &str = ".github/workflows/ci.yml";

enum Source {
    /// A count of `[conformance]` in `xtask/expected.toml`.
    Conformance(&'static str),
    /// The upstream commit `conformance/upstream.toml` names, as its first 8 characters.
    Commit,
    /// The text at a TOML file's keys.
    Toml(&'static str, &'static [&'static str]),
    /// What stands in a phrase on one line of a file.
    Phrase(&'static str, &'static str),
}

/// Each copy: the guide that keeps it, the phrase it stands in on one line (`{}` where it
/// stands), and what it copies.
const COPIES: [(&str, &str, Source); 10] = [
    (README, "commit `{}`", Source::Commit),
    (README, "{} pass (", Source::Conformance("passed")),
    (README, "({} of them run", Source::Conformance("ran_on_wasm")),
    (README, "{} fails under", Source::Conformance("failed")),
    (README, "{} are skipped", Source::Conformance("skipped")),
    (README, "Rust version is {}. ", Source::Toml("Cargo.toml", &RUST_VERSION)),
    (
        "CONTRIBUTING.md",
        "`cargo-public-api` {} and",
        Source::Phrase(CI, "cargo-public-api --version {} "),
    ),
    ("CONTRIBUTING.md", "pins (`{}`)", Source::Phrase(CI, "toolchain: {}")),
    (
        "xtask/README.md",
        "wasm-bindgen {} expands",
        Source::Phrase("Cargo.toml", "wasm-bindgen = \"={}\""),
    ),
    (
        "conformance/docs/what-runs.md",
        "from `.upstream/v{}`)",
        Source::Phrase("conformance/package.json", "\"@alchemy.run/domain\": \"{}\""),
    ),
];

/// Each copy that says other than what it copies, and how many copies there are.
pub(crate) fn check() -> Fallible<(Found, usize)> {
    let mut found = Found::new();
    example(&mut found)?;
    for (file, phrase, source) in &COPIES {
        let (pinned, named) = source.read()?;
        match located(file, phrase)?.as_slice() {
            [(_, says)] if *says == pinned => {}
            [(line, says)] => found
                .push(format!("{file}:{line}: says {says} in `{phrase}`, {named} pins {pinned}")),
            [] => found.push(format!("{file}: no line has `{phrase}`, the copy of {named}")),
            many => {
                let lines: Vec<String> = many.iter().map(|(line, _)| line.to_string()).collect();
                found.push(format!(
                    "{file}:{}: each has `{phrase}`, where one copy of {named} is",
                    lines.join(",")
                ));
            }
        }
    }
    Ok((found, COPIES.len() + 1))
}

impl Source {
    /// Its value, and what it is.
    fn read(&self) -> Fallible<(String, String)> {
        Ok(match *self {
            Source::Conformance(key) => {
                let count = Expected::read()?.count(&["conformance", key])?;
                (count.to_string(), format!("conformance.{key} in {}", expected::PATH))
            }
            Source::Commit => {
                let commit = text_at(UPSTREAM, &["commit"])?;
                let short = commit
                    .get(..8)
                    .ok_or_else(|| format!("{UPSTREAM}: commit {commit} is short"))?;
                (short.to_string(), format!("commit in {UPSTREAM}, as its first 8 characters"))
            }
            Source::Toml(file, keys) => {
                (text_at(file, keys)?, format!("{} in {file}", keys.join(".")))
            }
            Source::Phrase(file, phrase) => match located(file, phrase)?.as_slice() {
                [(_, value)] => (value.clone(), format!("`{phrase}` in {file}")),
                _ => return Err(format!("{file}: not one line has `{phrase}`").into()),
            },
        })
    }
}

/// Each value that stands in `phrase` in `file`, with its line's number.
fn located(file: &str, phrase: &str) -> Fallible<Vec<(usize, String)>> {
    values(&std::fs::read_to_string(root()?.join(file))?, phrase)
}

/// Each value that stands in `phrase` (`{}` where it stands) on a line of `text`, with its line's
/// number: a run of letters, digits, `.` and `-`, the shortest the rest of the phrase follows (with
/// nothing after `{}`, the whole run; with nothing before it, a whole run's start).
fn values(text: &str, phrase: &str) -> Fallible<Vec<(usize, String)>> {
    let (before, after) =
        phrase.split_once("{}").ok_or_else(|| format!("`{phrase}` has no {{}}"))?;
    let part = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    let mut values = Vec::new();
    for (number, line) in text.lines().enumerate() {
        for (at, _) in line.match_indices(before) {
            if before.is_empty() && line[..at].ends_with(part) {
                continue;
            }
            let rest = &line[at + before.len()..];
            let run = rest.find(|c| !part(c)).unwrap_or(rest.len());
            let end = if after.is_empty() {
                Some(run)
            } else {
                (1..=run).find(|&end| rest[end..].starts_with(after))
            };
            if let Some(end) = end.filter(|&end| end > 0) {
                values.push((number + 1, rest[..end].to_string()));
            }
        }
    }
    Ok(values)
}

/// README.md's example and the crate doc's are one, byte for byte, but for the crate doc's `//! `.
fn example(found: &mut Found) -> Fallible<()> {
    let readme = std::fs::read_to_string(root()?.join(README))?;
    let crate_doc = std::fs::read_to_string(root()?.join(CRATE_DOC))?;
    let doc_lines = crate_doc.lines().enumerate().filter_map(|(number, line)| {
        let doc = line.strip_prefix("//!")?;
        Some((number, doc.strip_prefix(' ').unwrap_or(doc)))
    });
    let (Some(readme), Some(doc)) = (body(readme.lines().enumerate()), body(doc_lines)) else {
        found.push(format!("{README} or {CRATE_DOC} has no example, a `{EXAMPLE}` block"));
        return Ok(());
    };
    let said = |file: &str, line: Option<&(usize, &str)>| match line {
        Some((number, text)) => format!("{file}:{} has `{text}`", number + 1),
        None => format!("{file}'s example has ended"),
    };
    let lines = readme.len().max(doc.len());
    if let Some(at) = (0..lines).find(|&at| readme.get(at).map(|l| l.1) != doc.get(at).map(|l| l.1))
    {
        found.push(format!(
            "the crate doc's example is README.md's, byte for byte: {}, {}",
            said(CRATE_DOC, doc.get(at)),
            said(README, readme.get(at)),
        ));
    }
    Ok(())
}

/// The lines of the first example `lines` hold, inside its fences, each with its index.
fn body<'a>(lines: impl Iterator<Item = (usize, &'a str)>) -> Option<Vec<(usize, &'a str)>> {
    let mut lines = lines.skip_while(|(_, line)| *line != EXAMPLE);
    lines.next()?;
    Some(lines.take_while(|(_, line)| *line != "```").collect())
}
