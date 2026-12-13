//! Where the doc of a thing to learn is: at its declaration, or followed from the `pub use` that
//! re-exports it; and the doc of the module or item an `#examples` link names.

use crate::api;
use crate::rules::{files, has_extension};
use crate::{Fallible, root};
use std::path::Path;

/// A doc comment: the file it is in, from the root, the line of the item it documents, and each of
/// its lines, with its line number in the file and its text.
pub(super) struct Doc {
    pub(super) file: String,
    pub(super) item: usize,
    pub(super) lines: Vec<(usize, String)>,
}

/// The doc of the module or the item `segments` names from the crate's root: a module's `//!`
/// doc, or an item's of the kind rustdoc's `disambiguator` says (`trait@`, `derive@`), or of any
/// kind a thing to learn has when it says none.
pub(super) fn linked_doc(disambiguator: &str, segments: &[&str]) -> Fallible<Option<Doc>> {
    let kinds: &[&str] = match disambiguator {
        "" => &api::TAUGHT,
        "macro" | "derive" | "attr" => &["use", "macro"],
        "mod" | "module" => &[],
        kind => &[kind],
    };
    if let Some(module) =
        module_file(segments).filter(|_| matches!(disambiguator, "" | "mod" | "module"))
    {
        let lines = read(&module)?;
        let lines = (lines.iter().enumerate())
            .map_while(|(at, line)| Some((at + 1, doc_text(line, "//!")?.to_string())))
            .collect();
        return Ok(Some(Doc { file: module, item: 1, lines }));
    }
    let Some((name, path)) = segments.split_last() else { return Ok(None) };
    let Some(module) = module_file(path) else { return Ok(None) };
    for kind in kinds {
        if let Some(doc) = declared(&module, name, kind, 0)? {
            return Ok(Some(doc));
        }
    }
    Ok(None)
}

/// The text of `line`, a line of a doc comment that starts with `marker` (`///`, `//!`).
fn doc_text<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let text = line.trim_start().strip_prefix(marker)?;
    Some(text.strip_prefix(' ').unwrap_or(text))
}

/// The file of the module `segments` names from the crate's root, `src/lib.rs` for none.
pub(super) fn module_file(segments: &[&str]) -> Option<String> {
    segments.iter().try_fold("src/lib.rs".to_string(), |file, segment| child(&file, segment))
}

/// The file of the module `name` the module in `file` declares: `name.rs` or `name/mod.rs` in its
/// directory, which is a `mod.rs`'s or `lib.rs`'s own and a `module.rs`'s `module/`.
fn child(file: &str, name: &str) -> Option<String> {
    let dir = match file.rsplit_once('/') {
        Some((dir, "mod.rs" | "lib.rs")) => dir.to_string(),
        _ => file.strip_suffix(".rs")?.to_string(),
    };
    [format!("{dir}/{name}.rs"), format!("{dir}/{name}/mod.rs")]
        .into_iter()
        .find(|candidate| root().is_ok_and(|root| root.join(candidate).is_file()))
}

/// The lines of `file`, from the root.
fn read(file: &str) -> Fallible<Vec<String>> {
    let text = std::fs::read_to_string(root()?.join(file))?;
    Ok(text.lines().map(String::from).collect())
}

/// The doc of the item `name` of `kind` the module in `file` holds: declared there, or re-exported
/// with a `pub use` this follows to its declaration, or to the `pub use` of another crate's item.
/// A macro is declared where its `macro_rules!` is: `#[macro_export]` puts it at the root.
pub(super) fn declared(file: &str, name: &str, kind: &str, depth: usize) -> Fallible<Option<Doc>> {
    if depth > 8 {
        return Ok(None);
    }
    if kind == "macro" {
        return macro_rules(name);
    }
    let lines = read(file)?;
    // A re-export is listed as a `use`: its doc is where the path it names leads.
    if kind != "use"
        && let Some(at) = lines.iter().position(|line| declares(line, kind, name))
    {
        return Ok(Some(doc_above(file, &lines, at)));
    }
    for (at, statement) in uses(&lines) {
        let Some(path) = brings(&statement, name) else { continue };
        let (first, rest) = path.split_first().ok_or("a pub use of no path")?;
        let base = match first.as_str() {
            "crate" => Some("src/lib.rs".to_string()),
            "self" => Some(file.to_string()),
            "super" => parent(file),
            module => child(file, module),
        };
        let local = matches!(first.as_str(), "crate" | "self" | "super") || base.is_some();
        match base
            .and_then(|base| rest.iter().try_fold(base, |file, segment| child(&file, segment)))
        {
            Some(module) => {
                if let Some(doc) = declared(&module, name, kind, depth + 1)? {
                    return Ok(Some(doc));
                }
            }
            None if !local => return Ok(Some(doc_above(file, &lines, at))),
            None => {}
        }
    }
    Ok(None)
}

/// The file of the module above the one in `file`.
fn parent(file: &str) -> Option<String> {
    let path = Path::new(file);
    let dir = path.parent()?;
    let module_dir = if matches!(path.file_name()?.to_str()?, "mod.rs" | "lib.rs") {
        dir.parent()?
    } else {
        dir
    };
    let module_dir = module_dir.to_str()?;
    if module_dir == "src" {
        return Some("src/lib.rs".to_string());
    }
    let mod_rs = format!("{module_dir}/mod.rs");
    if root().is_ok_and(|root| root.join(&mod_rs).is_file()) {
        Some(mod_rs)
    } else {
        Some(format!("{module_dir}.rs"))
    }
}

/// Whether `line` declares the public item `name` of `kind` (`pub struct Name`, `pub async fn name`).
fn declares(line: &str, kind: &str, name: &str) -> bool {
    let Some(mut rest) = line.trim_start().strip_prefix("pub ") else { return false };
    while let Some(after) =
        ["const ", "async ", "unsafe "].iter().find_map(|q| rest.strip_prefix(q))
    {
        rest = after;
    }
    rest.strip_prefix(kind)
        .and_then(|rest| rest.strip_prefix(' '))
        .and_then(|rest| rest.strip_prefix(name))
        .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// Each `pub use` statement of `lines`, joined into one line, with the index of its first.
fn uses(lines: &[String]) -> Vec<(usize, String)> {
    let mut statements = Vec::new();
    let mut open: Option<(usize, String)> = None;
    for (at, line) in lines.iter().enumerate() {
        let line = line.trim();
        if open.is_none() && line.starts_with("pub use ") {
            open = Some((at, String::new()));
        }
        if let Some((_, statement)) = open.as_mut() {
            statement.push_str(line);
            statement.push(' ');
            if line.ends_with(';') {
                statements.extend(open.take());
            }
        }
    }
    statements
}

/// The path a `use` or `pub use` statement brings `name` from, if it may bring it:
/// `use a::b::{c, name};`, `use a::{b::name, c};`, `use a::b::name;` and `use a::b::*;` from `a::b`.
pub(super) fn brings(statement: &str, name: &str) -> Option<Vec<String>> {
    let statement = statement.trim();
    let used = statement.strip_prefix("pub ").unwrap_or(statement).strip_prefix("use ")?;
    let mut paths = Vec::new();
    flatten("", used.trim_end().strip_suffix(';')?, &mut paths);
    paths.iter().find_map(|path| {
        let (from, brought) = path.rsplit_once("::")?;
        (brought == name || brought == "*").then(|| from.split("::").map(String::from).collect())
    })
}

/// Each path the use tree `tree` names, after `prefix`: `a::{b, c::{d, e}}` names `a::b`,
/// `a::c::d` and `a::c::e`.
fn flatten(prefix: &str, tree: &str, paths: &mut Vec<String>) {
    let tree = tree.trim();
    let Some((head, group)) = tree.split_once('{') else {
        paths.push(format!("{prefix}{tree}"));
        return;
    };
    let group = group.trim_end().strip_suffix('}').unwrap_or(group);
    let (mut depth, mut start) = (0_usize, 0);
    for (at, c) in group.char_indices().chain([(group.len(), ',')]) {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let part = group[start..at].trim();
                if !part.is_empty() {
                    flatten(&format!("{prefix}{head}"), part, paths);
                }
                start = at + 1;
            }
            _ => {}
        }
    }
}

/// The doc of the `macro_rules!` macro `name`, wherever in `src/` it is.
fn macro_rules(name: &str) -> Fallible<Option<Doc>> {
    let mut found = None;
    for file in files()?.iter().filter(|file| file.starts_with("src/") && has_extension(file, "rs"))
    {
        let lines = read(file)?;
        let declaration = format!("macro_rules! {name} ");
        if let Some(at) = lines.iter().position(|line| line.trim_start().starts_with(&declaration))
        {
            if found.is_some() {
                return Ok(None);
            }
            found = Some(doc_above(file, &lines, at));
        }
    }
    Ok(found)
}

/// The `///` doc above the item at index `at` of `lines`, read up over its attributes.
fn doc_above(file: &str, lines: &[String], at: usize) -> Doc {
    let mut doc = Vec::new();
    let mut above = at;
    while above > 0 {
        above -= 1;
        let line = lines[above].trim();
        if let Some(text) = doc_text(line, "///") {
            doc.push((above + 1, text.to_string()));
        } else if line.ends_with(']') && !line.starts_with("#[") {
            match lines[..above].iter().rposition(|line| line.trim_start().starts_with("#[")) {
                Some(start) => above = start,
                None => break,
            }
        } else if !line.starts_with("#[") {
            break;
        }
    }
    doc.reverse();
    Doc { file: file.to_string(), item: at + 1, lines: doc }
}

#[cfg(test)]
mod tests {
    use super::brings;

    #[test]
    fn a_use_brings_a_name_from_the_path_its_group_is_under_nested_or_not() {
        let from = |statement| brings(statement, "Decider");
        let telemetry = Some(vec!["a".to_string(), "telemetry".to_string()]);
        assert_eq!(from("use a::telemetry::{Counter, Decider};"), telemetry);
        assert_eq!(from("use a::{model, telemetry::{Decider, Link}};"), telemetry);
        assert_eq!(from("pub use a::telemetry::*;"), telemetry);
        assert_eq!(from("use a::telemetry::Decider as Spanned;"), None);
        assert_eq!(from("use a::model;"), None);
    }
}
