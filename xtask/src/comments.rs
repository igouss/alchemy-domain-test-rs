//! The `comments` check: each crate's `//` comment lines, and its doc lines on items no user
//! reaches, held to their pins in `[comments]` of `xtask/expected.toml`. A comment says what the
//! code cannot, so one more is a committed choice, as a guide that grows is.
//!
//! It reads each file lexically, strings and comments told apart from code. A line is `plain` when
//! a `//` comment that is no doc starts on it, after code or not. It is a private doc when it is a
//! `///` or `//!` line on an item no user reaches, read from the item's own visibility:
//! `unreachable_pub` is `forbid` in every crate, so a bare `pub` is reachable and anything else is
//! not, but a `pub` field, which has its struct's reach. A variant and a trait's item have their
//! enum's or trait's, and a variant's field its variant's; a field and an inherent impl's item
//! without `pub` are private. A doc on an impl block, or on an item of a trait's impl,
//! is not counted: whether rustdoc shows it is the implementing type's, which is not resolved. A
//! module's `//!` has its `mod` declaration's reach (through `#[path]`), and a library's root is
//! public. Nothing in `tests` or `xtask`, which are no library, is reachable. A block comment is
//! refused: written as `//` lines, it is counted.

use crate::expected::{self, Expected};
use crate::outcome::Outcome;
use crate::rules::{Found, has_extension};
use crate::{Fallible, root};
use std::collections::BTreeMap;

mod scan;

use scan::{Comment, Line, scan};

/// The crates, by the directory their files are under, and whether a user reaches into them.
const CRATES: [(&str, bool); 8] = [
    ("src", true),
    ("derive", true),
    ("wasm", true),
    ("wasm-driver", true),
    ("examples", true),
    ("benches", false),
    ("tests", false),
    ("xtask", false),
];

/// The tables of `[comments]` in `xtask/expected.toml`, each the pins of one count by crate, and
/// what it counts.
const COUNTS: [(&str, &str); 2] =
    [("plain", "`//` comment lines"), ("private-docs", "doc lines on private items")];

/// A crate's counts, in the order of `COUNTS`.
type Counts = [usize; 2];

/// Each crate's counts held to their pins: what fails, then each count under its pin.
pub(crate) fn check(files: &[String]) -> Fallible<Outcome> {
    let (mut found, counted) = count(files)?;
    let expected = Expected::read()?;
    let path = expected::PATH;
    let mut under = Found::new();
    for (n, (table, what)) in COUNTS.into_iter().enumerate() {
        let pins = expected.table(&["comments", table])?;
        for (krate, _) in CRATES {
            let lines = i64::try_from(counted.get(krate).map_or(0, |counts| counts[n]))?;
            match pins.get(krate) {
                None => found.push(format!("{krate} has no pin in [comments.{table}] of {path}")),
                Some(&pin) if lines > pin => found.push(format!(
                    "{krate} has {lines} {what}, pinned {pin}: say it in code, or raise \
                     comments.{table}.{krate} in {path} in the same commit"
                )),
                Some(&pin) if lines < pin => {
                    under.push(format!("{krate} has {lines} {what}, pinned {pin}: lower its pin"));
                }
                Some(_) => {}
            }
        }
        for pinned in pins.keys().filter(|pinned| !CRATES.iter().any(|(krate, _)| krate == pinned))
        {
            found.push(format!("comments.{table}.{pinned} in {path} pins no crate: take it out"));
        }
    }
    let shown: Vec<String> = CRATES
        .iter()
        .map(|(krate, _)| {
            let [plain, docs] = counted.get(krate).copied().unwrap_or_default();
            format!("{krate}={plain}/{docs}")
        })
        .collect();
    let mut outcome = Outcome::found(found, "TRIPWIRE");
    outcome.detail = format!("plain/private-docs {}: {}", shown.join(" "), outcome.detail);
    outcome.problems.extend(under);
    Ok(outcome)
}

/// Each crate's counts, and what keeps a file from being counted: a block comment, a file in no
/// crate, a library's file no `mod` declares.
fn count(files: &[String]) -> Fallible<(Found, BTreeMap<&'static str, Counts>)> {
    let mut texts = BTreeMap::new();
    for file in files.iter().filter(|file| has_extension(file, "rs")) {
        texts.insert(file.as_str(), std::fs::read_to_string(root()?.join(file))?);
    }
    let modules = declared(&texts);
    let (mut found, mut counted) = (Found::new(), BTreeMap::new());
    for (file, text) in &texts {
        let Some((krate, library)) =
            CRATES.iter().find(|(krate, _)| file.starts_with(&format!("{krate}/")))
        else {
            found.push(format!("{file}: in no crate of CRATES in xtask/src/comments.rs"));
            continue;
        };
        let (lines, blocks) = scan(text);
        for line in blocks {
            found.push(format!(
                "{file}:{line}: a block comment: write it as `//` lines, which are counted"
            ));
        }
        let counts: &mut Counts = counted.entry(*krate).or_default();
        counts[0] += lines.iter().filter(|line| line.comment == Some(Comment::Plain)).count();
        counts[1] += if !library {
            lines
                .iter()
                .filter(|line| matches!(line.comment, Some(Comment::Outer | Comment::Inner)))
                .count()
        } else if file.ends_with("src/lib.rs") {
            private_docs(&lines, Reach::Public).count()
        } else if let Some(&public) = modules.get(*file) {
            private_docs(&lines, if public { Reach::Public } else { Reach::Private }).count()
        } else {
            found.push(format!("{file}: no `mod` declares it"));
            0
        };
    }
    Ok((found, counted))
}

/// Each file a `mod` declares, and whether the declaration is `pub`: `dir/name.rs` and
/// `dir/name/mod.rs` for one written `mod name;`, or the file its `#[path]` names.
fn declared(texts: &BTreeMap<&str, String>) -> BTreeMap<String, bool> {
    let mut modules = BTreeMap::new();
    for (file, text) in texts {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        let base = match name {
            "lib.rs" | "main.rs" | "mod.rs" => dir.to_string(),
            _ => file.trim_end_matches(".rs").to_string(),
        };
        let mut path = None;
        for line in text.lines().map(str::trim).filter(|line| !line.starts_with("//")) {
            if let Some((named, _)) =
                line.strip_prefix("#[path = \"").and_then(|rest| rest.split_once('"'))
            {
                path = Some(named);
            }
            let Some(item) = after_attributes(line).filter(|item| !item.is_empty()) else {
                continue;
            };
            let (visibility, item) = visibility(item);
            if let Some(module) = item.strip_prefix("mod ").and_then(|rest| rest.strip_suffix(';'))
            {
                let files = match path {
                    Some(path) => vec![joined(dir, path)],
                    None => vec![format!("{base}/{module}.rs"), format!("{base}/{module}/mod.rs")],
                };
                modules.extend(files.into_iter().map(|file| (file, visibility == Visibility::Pub)));
            }
            path = None;
        }
    }
    modules
}

/// `path` from the directory `dir`, its `..` taken out.
fn joined(dir: &str, path: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// Whether a user reaches an item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reach {
    Public,
    Private,
    /// An impl's: the implementing type's.
    Unresolved,
}

#[derive(PartialEq, Eq)]
enum Visibility {
    Pub,
    /// `pub(crate)`, `pub(super)`, `pub(in ..)`.
    Restricted,
    Inherited,
}

/// The doc lines of a module whose `//!` has the reach `module` that are on private items.
fn private_docs<'a>(lines: &'a [Line<'_>], module: Reach) -> impl Iterator<Item = usize> + 'a {
    (0..lines.len()).filter(move |&n| {
        let reach = match lines[n].comment {
            Some(Comment::Outer) => documented(lines, n),
            Some(Comment::Inner) => match lines[n].opener.and_then(|open| header(lines, open)) {
                Some((at, text)) => reach(lines, at, &text, false),
                None if lines[n].opener.is_none() => module,
                None => Reach::Private,
            },
            _ => return false,
        };
        reach == Reach::Private
    })
}

/// The reach of the item the `///` on line `n` documents: the first line after its docs and
/// attributes.
fn documented(lines: &[Line<'_>], n: usize) -> Reach {
    let (mut at, mut exported) = (n + 1, false);
    while let Some(line) = lines.get(at) {
        if line.text.is_empty() || (line.comment.is_some() && line.text.starts_with("//")) {
            at += 1;
            continue;
        }
        exported |= line.text.starts_with("#[macro_export]");
        match after_attributes(line.text) {
            Some("") => at += 1,
            Some(item) => return reach(lines, at, item, exported),
            None => {
                at += 1;
                while lines.get(at).is_some_and(|next| next.nesting > line.nesting) {
                    at += 1;
                }
            }
        }
    }
    Reach::Private
}

/// The reach of `item`, written on line `n`; `exported` when it is a `#[macro_export]` macro.
fn reach(lines: &[Line<'_>], n: usize, item: &str, exported: bool) -> Reach {
    let (visibility, item) = visibility(item);
    match visibility {
        Visibility::Restricted => return Reach::Private,
        Visibility::Inherited if exported => return Reach::Public,
        Visibility::Inherited if keyword(item) == "impl" => return Reach::Unresolved,
        Visibility::Pub | Visibility::Inherited => {}
    }
    let Some(open) = lines[n].opener else {
        return if visibility == Visibility::Pub { Reach::Public } else { Reach::Private };
    };
    let Some((at, header)) = header(lines, open) else {
        let variant = lines[open].text.starts_with(char::is_uppercase);
        return match visibility {
            Visibility::Inherited if variant => reach(lines, open, lines[open].text, false),
            Visibility::Pub => Reach::Public,
            _ => Reach::Private,
        };
    };
    match (visibility, keyword(visibility_stripped(&header))) {
        (Visibility::Pub, "struct" | "union") | (Visibility::Inherited, "enum" | "trait") => {
            reach(lines, at, &header, false)
        }
        (Visibility::Pub, _) => Reach::Public,
        (_, "impl") if header.split_whitespace().any(|word| word == "for") => Reach::Unresolved,
        _ => Reach::Private,
    }
}

/// The item that opens the block whose `{` is on line `open`: the line it starts on, and its
/// text up to the `{`. None for a block no item opens (a closure's, an expression's).
fn header(lines: &[Line<'_>], open: usize) -> Option<(usize, String)> {
    let mut at = open;
    loop {
        let text = after_attributes(lines[at].text).unwrap_or_default();
        let opens = ["enum", "trait", "impl", "struct", "union", "fn", "mod"];
        if opens.contains(&keyword(visibility_stripped(text))) {
            let joined: Vec<&str> = lines[at..=open].iter().map(|line| line.text).collect();
            return Some((at, joined.join(" ")));
        }
        let before = lines[at.checked_sub(1)?].text;
        if before.is_empty() || before.starts_with("//") || before.starts_with('#') {
            return None;
        }
        if before.ends_with([';', '{', '}']) {
            return None;
        }
        at -= 1;
    }
}

fn visibility(text: &str) -> (Visibility, &str) {
    if let Some(rest) = text.strip_prefix("pub(") {
        let rest = rest.split_once(')').map_or(rest, |(_, rest)| rest);
        return (Visibility::Restricted, rest.trim_start());
    }
    match text.strip_prefix("pub") {
        Some(rest) if rest.starts_with(char::is_whitespace) => (Visibility::Pub, rest.trim_start()),
        _ => (Visibility::Inherited, text),
    }
}

fn visibility_stripped(text: &str) -> &str {
    visibility(text).1
}

/// The keyword an item starts with, past `unsafe`, `async`, `const` and `default`.
fn keyword(item: &str) -> &str {
    let mut item = item;
    while let Some(rest) = ["unsafe ", "async ", "const ", "default "]
        .iter()
        .find_map(|qualifier| item.strip_prefix(qualifier))
    {
        item = rest.trim_start();
    }
    item.split(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or_default()
}

/// What `line` holds past its attributes; None when one goes on to the next line.
fn after_attributes(line: &str) -> Option<&str> {
    let mut text = line;
    while text.starts_with("#[") || text.starts_with("#![") {
        let mut depth = 0_usize;
        let end = text.char_indices().find_map(|(at, c)| {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                _ => {}
            }
            None
        })?;
        text = text[end + 1..].trim_start();
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of each line `source` counts as `kind`, in a module that `module` reaches.
    fn counted(source: &str, module: Reach) -> (Vec<&str>, Vec<&str>) {
        let (lines, _) = scan(source);
        let plain = lines.iter().filter(|line| line.comment == Some(Comment::Plain));
        let docs = private_docs(&lines, module).map(|n| lines[n].text);
        (plain.map(|line| line.text).collect(), docs.collect())
    }

    #[test]
    fn a_plain_comment_counts_wherever_it_starts_but_in_a_literal() {
        let source = "// a\nlet x = 1; // b\nlet s = \"// no\";\nlet r = r#\"// \"no\"#;\n\
            let m = \"a\n// no\";\n/// doc\n//// c\nlet q = '\"'; // d\nfn f<'a>() {} // e\n";
        assert_eq!(
            counted(source, Reach::Private).0,
            ["// a", "let x = 1; // b", "//// c", "let q = '\"'; // d", "fn f<'a>() {} // e"]
        );
    }

    #[test]
    fn a_doc_is_private_unless_its_item_or_its_enum_or_trait_is_pub() {
        let source = "/// A\npub struct A {\n    /// f\n    pub f: u8,\n    /// g\n    g: u8,\n}\n\
            /// B\npub(crate) enum B {\n    /// V\n    V,\n}\n/// C\npub trait C\nwhere\n    Self: Sized,\n{\n\
            /// m\n    fn m(&self);\n}\n/// I\nimpl C for A {\n    /// m2\n    fn m(&self) {}\n}\n\
            impl A {\n    /// n\n    fn n(&self) {}\n    /// p\n    pub fn p(&self) {}\n}\n\
            /// d\n#[macro_export]\nmacro_rules! d {\n    () => {};\n}\n/// e\n#[cfg_attr(\n    test,\n    \
            derive(Debug)\n)]\nfn e() {}\npub(crate) struct H {\n    /// h\n    pub h: u8,\n}\npub enum E {\n    /// w\n    W {\n        /// x\n        x: u8,\n    },\n}\npub(crate) enum F {\n    W {\n        /// y\n        y: u8,\n    },\n}\n";
        assert_eq!(
            counted(source, Reach::Public).1,
            ["/// g", "/// B", "/// V", "/// n", "/// e", "/// h", "/// y"]
        );
    }

    #[test]
    fn a_module_doc_has_the_reach_of_its_declaration() {
        assert_eq!(counted("//! m\n", Reach::Public).1, Vec::<&str>::new());
        assert_eq!(counted("//! m\n", Reach::Private).1, ["//! m"]);
        let texts = BTreeMap::from([
            (
                "src/lib.rs",
                "pub mod a;\nmod b;\n#[cfg(test)]\n#[path = \"../tests/x.rs\"]\nmod c;\n"
                    .to_string(),
            ),
            ("src/a.rs", "#[cfg(test)] mod d;\n".to_string()),
        ]);
        let modules = declared(&texts);
        let reach = |file: &str| modules.get(file).copied();
        assert_eq!(
            ["src/a.rs", "src/b/mod.rs", "tests/x.rs", "src/a/d.rs"].map(reach),
            [Some(true), Some(false), Some(false), Some(false)]
        );
    }
}
