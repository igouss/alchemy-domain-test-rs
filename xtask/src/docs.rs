//! The checks of the guides: each one's size held to its pin, each code block names its
//! language, and each Rust block ran as a doctest.

use crate::expected::{self, Expected};
use crate::rules::{Found, has_extension};
use crate::traced::Listed;
use crate::{Fallible, root};
use std::path::{Component, Path, PathBuf};

/// The words rustdoc reads in a code block's info string as Rust, or as how to test it.
const RUSTDOC_WORDS: [&str; 11] = [
    "rust",
    "ignore",
    "no_run",
    "should_panic",
    "compile_fail",
    "test_harness",
    "standalone_crate",
    "edition2015",
    "edition2018",
    "edition2021",
    "edition2024",
];

/// Of those, the words that keep a block from running: unchecked, or only compiled.
pub(crate) fn not_run(word: &str) -> bool {
    matches!(word, "ignore" | "no_run") || word.starts_with("ignore-")
}

/// Whether rustdoc reads a block whose info string holds `words` as Rust: they name `rust`, or
/// they are all rustdoc's (an error code, `E0277`, among them).
pub(crate) fn is_rust(words: &[&str]) -> bool {
    let rustdoc = |word: &&str| {
        let code = word
            .strip_prefix('E')
            .is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()));
        RUSTDOC_WORDS.contains(word) || word.starts_with("ignore-") || code
    };
    words.contains(&"rust") || words.iter().all(rustdoc)
}

/// Every markdown file's code blocks name their language, no Rust block is kept from running, and
/// each Rust block is a doctest the runs of `cargo test` `listed`, by its file and line in their
/// logs. And how many Rust blocks there are.
pub(crate) fn blocks(files: &[String], listed: &Listed) -> Fallible<(Found, usize)> {
    let mut found = Found::new();
    let mut rust = 0;
    for file in files.iter().filter(|file| has_extension(file, "md")) {
        let text = std::fs::read_to_string(root()?.join(file))?;
        for (line, info) in openings(&text) {
            let words = words(info);
            if words.is_empty() {
                found.push(format!("{file}:{line}: a code block that names no language"));
            } else if is_rust(&words) {
                rust += 1;
                if let Some(word) = words.iter().find(|word| not_run(word)) {
                    found.push(format!(
                        "{file}:{line}: a Rust block marked {word}, which never runs"
                    ));
                } else if !listed.ran_block(file, line) {
                    found.push(format!(
                        "{file}:{line}: a Rust block no doctest ran: make the file an item's doc, \
                         `#[doc = include_str!(..)]` under `cfg(doctest)`"
                    ));
                }
            }
        }
    }
    Ok((found, rust))
}

/// The words of a code block's info string.
pub(crate) fn words(info: &str) -> Vec<&str> {
    info.split(|c: char| c == ',' || c.is_whitespace()).filter(|word| !word.is_empty()).collect()
}

/// The table of `xtask/expected.toml` that pins each guide's size, in bytes.
const SIZES: &str = "guides";

/// The markdown files that are not guides, each a file or a directory (ending in `/`), with why.
/// Every other markdown file of the tree is a guide.
pub(crate) const NOT_GUIDES: [(&str, &str); 3] = [
    ("CHANGELOG.md", "a history, which grows by design"),
    ("conformance/RESULTS.md", "the record of a conformance run, kept as that run left it"),
    ("conformance/docs/results/", "the record of a conformance run, kept as that run left it"),
];

/// Whether the entry `path` of `NOT_GUIDES` names `file`.
fn names(path: &str, file: &str) -> bool {
    if path.ends_with('/') { file.starts_with(path) } else { file == path }
}

/// The guides found, and the markdown files `NOT_GUIDES` names.
pub(crate) struct Guides {
    pub(crate) guides: usize,
    pub(crate) not_guides: usize,
}

/// Each markdown file is a guide or one `NOT_GUIDES` names, and each of its entries names one;
/// each guide is at most the bytes its pin in `[guides]` says, each has a pin, and each pin is a
/// guide's: what fails that, then each guide under its pin, and how many files there are of each.
pub(crate) fn sizes(files: &[String]) -> Fallible<(Found, Found, Guides)> {
    let pins = Expected::read()?.table(&[SIZES])?;
    let (not_guides, guides): (Vec<&str>, Vec<&str>) = files
        .iter()
        .map(String::as_str)
        .filter(|file| has_extension(file, "md"))
        .partition(|file| NOT_GUIDES.iter().any(|(path, _)| names(path, file)));
    let (mut found, mut under) = (Found::new(), Found::new());
    for (path, _) in NOT_GUIDES {
        if !not_guides.iter().any(|file| names(path, file)) {
            found.push(format!("NOT_GUIDES in xtask/src/docs.rs names {path}, which no markdown file is: take it out"));
        }
    }
    let path = expected::PATH;
    for guide in &guides {
        let bytes = i64::try_from(std::fs::metadata(root()?.join(guide))?.len())?;
        match pins.get(*guide) {
            None => found.push(format!(
                "{guide} is {bytes} bytes and has no pin: a new guide adds one to [{SIZES}] in {path}, in \
                 the same commit, and a file that is no guide is named in NOT_GUIDES in xtask/src/docs.rs, \
                 with why"
            )),
            Some(&pin) if bytes > pin => found.push(format!(
                "{guide} is {bytes} bytes, pinned {pin}: a guide that grows raises its pin in {path}, in \
                 the same commit"
            )),
            Some(&pin) if bytes < pin => {
                under.push(format!("{guide} is {bytes} bytes, pinned {pin}: lower its pin"));
            }
            Some(_) => {}
        }
    }
    for pinned in pins.keys().filter(|pinned| !guides.contains(&pinned.as_str())) {
        found.push(format!("{SIZES}.\"{pinned}\" in {path} pins no guide: take it out"));
    }
    Ok((found, under, Guides { guides: guides.len(), not_guides: not_guides.len() }))
}

/// The line number and the info string of each code block's opening fence.
fn openings(text: &str) -> Vec<(usize, &str)> {
    let mut open: Option<(char, usize)> = None;
    let mut found = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim_start();
        let Some(fence @ ('`' | '~')) = line.chars().next() else { continue };
        let info = line.trim_start_matches(fence);
        let length = line.len() - info.len();
        if length < 3 {
            continue;
        }
        let info = info.trim();
        match open {
            None => {
                found.push((number + 1, info));
                open = Some((fence, length));
            }
            Some((opened, at_least))
                if opened == fence && length >= at_least && info.is_empty() =>
            {
                open = None;
            }
            Some(_) => {}
        }
    }
    found
}

/// `path` taken from `dir`, its `..` and `.` resolved, written with `/`.
pub(crate) fn joined(dir: &Path, path: &str) -> String {
    let mut joined = PathBuf::from(dir);
    for component in Path::new(path).components() {
        match component {
            Component::ParentDir => {
                joined.pop();
            }
            Component::Normal(name) => joined.push(name),
            _ => {}
        }
    }
    let names: Vec<String> =
        joined.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    names.join("/")
}
