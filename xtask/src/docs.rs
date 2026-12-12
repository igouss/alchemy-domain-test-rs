//! The check of the markdown's code blocks: each names its language, each Rust block runs as a
//! doctest, and each guide, and each file with a Rust block, is included where rustdoc runs them.

use crate::rules::{Found, has_extension};
use crate::{Fallible, root};
use std::collections::BTreeSet;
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
fn not_run(word: &str) -> bool {
    matches!(word, "ignore" | "no_run") || word.starts_with("ignore-")
}

/// Every markdown file's code blocks name their language, and no Rust block is kept from running.
/// Each file with a Rust block, and each guide under `docs/`, is the doc of an item through
/// `#[doc = include_str!(..)]`, so that `cargo test` runs its blocks.
pub(crate) fn blocks(files: &[String]) -> Fallible<Found> {
    let included = included(files)?;
    let mut found = Found::new();
    for file in files.iter().filter(|file| has_extension(file, "md")) {
        let text = std::fs::read_to_string(root()?.join(file))?;
        let mut rust = false;
        for (line, info) in openings(&text) {
            let words: Vec<&str> = info
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|w| !w.is_empty())
                .collect();
            if words.is_empty() {
                found.push(format!("{file}:{line}: a code block that names no language"));
                continue;
            }
            let is_rust = words
                .iter()
                .all(|word| RUSTDOC_WORDS.contains(word) || word.starts_with("ignore-"));
            if is_rust {
                rust = true;
                if let Some(word) = words.iter().find(|word| not_run(word)) {
                    found.push(format!(
                        "{file}:{line}: a Rust block marked {word}, which never runs"
                    ));
                }
            }
        }
        let guide = Path::new(file).parent() == Some(Path::new("docs"));
        if (rust || guide) && !included.contains(file) {
            found.push(format!("{file}: no item's doc includes it, so no doctest runs its blocks"));
        }
    }
    Ok(found)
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

/// The files a `.rs` file makes the doc of an item, with `doc = include_str!("..")`, as paths from
/// the root.
fn included(files: &[String]) -> Fallible<BTreeSet<String>> {
    const ATTRIBUTE: &str = "doc = include_str!(\"";
    let mut included = BTreeSet::new();
    for file in files.iter().filter(|file| has_extension(file, "rs")) {
        let text = std::fs::read_to_string(root()?.join(file))?;
        let dir = Path::new(file).parent().unwrap_or(Path::new(""));
        for (_, after) in
            text.match_indices(ATTRIBUTE).map(|(at, _)| text.split_at(at + ATTRIBUTE.len()))
        {
            let Some((path, _)) = after.split_once('"') else { continue };
            included.insert(joined(dir, path));
        }
    }
    Ok(included)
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
