//! The `examples` check: each thing to learn has a runnable example. Its doc has an `# Examples`
//! section whose first runnable Rust block ran as a doctest, or it links to a module's or an item's
//! that has one, `[..](crate::story#examples)`: one example may teach several items, each of which
//! says where it is.
//! The things are those the public API snapshots list with the default features and with `prove`;
//! the `public-api` check holds the snapshots to the API.

use crate::api;
use crate::docs::{is_rust, not_run, words};
use crate::rules::{Found, files, has_extension};
use crate::traced::Listed;
use crate::{Fallible, root};
use std::path::Path;

/// How the things to learn have their examples: their own, or a module's they link to.
pub(crate) struct Examples {
    pub(crate) own: usize,
    pub(crate) shared: usize,
}

/// Each thing to learn has an example of its own that ran, or links to another's that ran: what
/// fails that, and how many have each.
pub(crate) fn check(listed: &Listed) -> Fallible<(Found, Examples)> {
    let mut found = Found::new();
    let mut examples = Examples { own: 0, shared: 0 };
    for (kind, path) in api::learned()? {
        let mut segments: Vec<&str> = path.split("::").skip(1).collect();
        let name = segments.pop().ok_or_else(|| format!("{path}: a thing to learn at no path"))?;
        let Some(module) = module_file(&segments) else {
            found.push(format!("{path}: no file holds its module"));
            continue;
        };
        let Some(doc) = declared(&module, name, &kind, 0)? else {
            found.push(format!("{path}: no declaration of it is found from {module}"));
            continue;
        };
        let at = format!("{path} ({}:{})", doc.file, doc.item);
        match example(&doc, listed) {
            Example::Ran => examples.own += 1,
            Example::NotRun(line) => {
                found.push(format!("{at}: the Rust block of its examples at line {line} ran as no doctest"));
            }
            Example::None => match shared(&doc, listed)? {
                Some(Ok(())) => examples.shared += 1,
                Some(Err(problem)) => found.push(format!("{at}: {problem}")),
                None => found.push(format!(
                    "{at}: its doc has no `# Examples` section with a runnable Rust block, and links \
                     to no other's (`[..](crate::module#examples)`, `[..](crate::Item#examples)`)"
                )),
            },
        }
    }
    Ok((found, examples))
}

/// A doc comment: the file it is in, from the root, the line of the item it documents, and each of
/// its lines, with its line number in the file and its text.
struct Doc {
    file: String,
    item: usize,
    lines: Vec<(usize, String)>,
}

/// What a doc's `# Examples` section holds.
enum Example {
    /// A runnable Rust block that ran as a doctest.
    Ran,
    /// A runnable Rust block, at this line, that ran as none.
    NotRun(usize),
    /// No runnable Rust block, or no section.
    None,
}

/// The first runnable Rust block of `doc`'s `# Examples` section, and whether it ran: one rustdoc
/// neither ignores nor only compiles, and that is not `compile_fail`.
fn example(doc: &Doc, listed: &Listed) -> Example {
    let (mut in_examples, mut in_block) = (false, false);
    for (line, text) in &doc.lines {
        if let Some(info) = text.trim_start().strip_prefix("```") {
            if !in_block && in_examples {
                let words = words(info.trim_start_matches('`'));
                let runnable = is_rust(&words)
                    && !words.contains(&"compile_fail")
                    && !words.iter().any(|word| not_run(word));
                if runnable {
                    return if listed.ran_block(&doc.file, *line) {
                        Example::Ran
                    } else {
                        Example::NotRun(*line)
                    };
                }
            }
            in_block = !in_block;
        } else if !in_block && let Some(heading) = text.strip_prefix("# ") {
            in_examples = heading == "Examples";
        }
    }
    Example::None
}

/// Whether `doc` links to another's example, `[..](crate::module#examples)` or
/// `[..](crate::module::Item#examples)`, and if it does, what is wrong with the first it links to.
fn shared(doc: &Doc, listed: &Listed) -> Fallible<Option<Result<(), String>>> {
    let linked = doc.lines.iter().find_map(|(_, text)| {
        let (before, _) = text.split_once("#examples)")?;
        let (_, target) = before.rsplit_once("](")?;
        Some(target.to_string())
    });
    let Some(target) = linked else { return Ok(None) };
    let (disambiguator, path) = target.split_once('@').unwrap_or(("", &target));
    let mut segments = path.split("::");
    if segments.next() != Some("crate") {
        return Ok(Some(Err(format!(
            "it links to {target}#examples: a shared example is linked to from the crate's root, \
             crate::module#examples"
        ))));
    }
    let segments: Vec<&str> = segments.collect();
    let Some(linked) = linked_doc(disambiguator, &segments)? else {
        return Ok(Some(Err(format!("it links to {target}#examples, which is no module or item"))));
    };
    Ok(Some(match example(&linked, listed) {
        Example::Ran => Ok(()),
        Example::NotRun(line) => Err(format!(
            "it links to {target}#examples, whose Rust block at line {line} ran as no doctest"
        )),
        Example::None => {
            Err(format!("it links to {target}#examples, which has no runnable Rust block"))
        }
    }))
}

/// The doc of the module or the item `segments` names from the crate's root: a module's `//!`
/// doc, or an item's of the kind rustdoc's `disambiguator` says (`trait@`, `derive@`), or of any
/// kind a thing to learn has when it says none.
fn linked_doc(disambiguator: &str, segments: &[&str]) -> Fallible<Option<Doc>> {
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
fn module_file(segments: &[&str]) -> Option<String> {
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
fn declared(file: &str, name: &str, kind: &str, depth: usize) -> Fallible<Option<Doc>> {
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
        let base = match *first {
            "crate" => Some("src/lib.rs".to_string()),
            "self" => Some(file.to_string()),
            "super" => parent(file),
            module => child(file, module),
        };
        let local = matches!(*first, "crate" | "self" | "super") || base.is_some();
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

/// The path a `pub use` statement brings `name` from, if it may bring it: `pub use a::b::{c, name};`,
/// `pub use a::b::name;` and `pub use a::b::*;` from `a::b`.
fn brings<'a>(statement: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let used = statement.trim().strip_prefix("pub use ")?.strip_suffix(';')?;
    let (path, names) = if let Some((path, group)) = used.split_once("::{") {
        (path, group.trim_end().strip_suffix('}')?.split(',').map(str::trim).collect())
    } else {
        let (path, last) = used.rsplit_once("::")?;
        (path, vec![last.trim()])
    };
    names
        .iter()
        .any(|brought| *brought == name || *brought == "*")
        .then(|| path.split("::").collect())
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
