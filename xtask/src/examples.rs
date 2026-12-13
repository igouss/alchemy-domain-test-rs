//! The `examples` check: each thing to learn is shown in a runnable example. Its doc has an
//! `# Examples` section of its own whose runnable Rust blocks all ran as doctests; or it links to a
//! module's or an item's, `[..](crate::story#examples)`, whose blocks all ran and one of which names
//! it in the lines a reader sees: one example may teach several items, each of which says where it
//! is. A name two things share (`Decider`) is named beside the item's module: a path that ends
//! `telemetry::Decider`, or a `use` in the block that brings it from `telemetry`. The things are
//! those the public API snapshots list with the default features and with `prove`; the
//! `public-api` check holds the snapshots to the API. Those `[examples.unshown]` of
//! `xtask/expected.toml` lists, each with why, are counted apart.

mod doc;

use crate::Fallible;
use crate::api;
use crate::docs::{is_rust, not_run, words};
use crate::expected::Expected;
use crate::rules::Found;
use crate::traced::Listed;
use doc::{Doc, brings, declared, linked_doc, module_file};
use std::collections::BTreeSet;

/// How the things to learn are shown: in their own example, in one they link to, or not at all,
/// as `[examples.unshown]` of `xtask/expected.toml` lists.
pub(crate) struct Examples {
    pub(crate) own: usize,
    pub(crate) shared: usize,
    pub(crate) unshown: usize,
}

/// Each thing to learn is shown in an example of its own that ran, or in another's it links to
/// that ran, or is listed as unshown: what fails that, and how many are each.
pub(crate) fn check(listed: &Listed) -> Fallible<(Found, Examples)> {
    let mut found = Found::new();
    let mut unshown: BTreeSet<String> =
        Expected::read()?.reasons(&["examples", "unshown"])?.into_keys().collect();
    let mut examples = Examples { own: 0, shared: 0, unshown: unshown.len() };
    let learned = api::learned()?;
    let homonyms = homonyms(&learned);
    for (kind, path) in &learned {
        let (parents, name) =
            path.rsplit_once("::").ok_or_else(|| format!("{path}: a thing to learn at no path"))?;
        let parent = parents.rsplit_once("::").map_or(parents, |(_, parent)| parent);
        let sought = Sought { name, module: homonyms.contains(name).then_some(parent) };
        let segments: Vec<&str> = parents.split("::").skip(1).collect();
        let Some(module) = module_file(&segments) else {
            found.push(format!("{path}: no file holds its module"));
            continue;
        };
        let Some(doc) = declared(&module, name, kind, 0)? else {
            found.push(format!("{path}: no declaration of it is found from {module}"));
            continue;
        };
        let at = format!("{path} ({}:{})", doc.file, doc.item);
        let shown = match example(&doc, &sought, listed) {
            Example::Ran { .. } => {
                examples.own += 1;
                Shown::Yes
            }
            Example::NotRun(line) => Shown::Broken(format!(
                "the Rust block of its examples at line {line} ran as no doctest"
            )),
            Example::None => {
                let shown = shared(&doc, &sought, listed)?;
                if matches!(shown, Shown::Yes) {
                    examples.shared += 1;
                }
                shown
            }
        };
        let listed_unshown = unshown.remove(path.trim_start_matches("alchemy_domain_test::"));
        match (shown, listed_unshown) {
            (Shown::Yes, false) | (Shown::No(_), true) => {}
            (Shown::Yes, true) => {
                found.push(format!("{at}: an example shows it, so {UNSHOWN} lists it no more"));
            }
            (Shown::No(problem), false) | (Shown::Broken(problem), _) => {
                found.push(format!("{at}: {problem}"));
            }
        }
    }
    found.extend(
        unshown
            .into_iter()
            .map(|path| format!("{path}: {UNSHOWN} lists it, but it is no thing to learn")),
    );
    Ok((found, examples))
}

/// The names two or more things to learn share (`model::Decider`, `telemetry::Decider`).
fn homonyms(learned: &[(String, String)]) -> BTreeSet<&str> {
    let paths: BTreeSet<&str> = learned.iter().map(|(_, path)| path.as_str()).collect();
    let mut seen = BTreeSet::new();
    let names = paths.into_iter().filter_map(|path| path.rsplit_once("::").map(|(_, name)| name));
    names.filter(|name| !seen.insert(*name)).collect()
}

/// What a block names to show a thing to learn: its name, in a line a reader sees; and, for a
/// name another thing to learn has too, its module (`telemetry`), in a path that ends
/// `module::Name` or a `use` (hidden or not) that brings the name from it.
struct Sought<'a> {
    name: &'a str,
    module: Option<&'a str>,
}

/// Where the things to learn no example shows are listed, each by its path from the crate's root
/// (`telemetry::Tracer`), with why.
const UNSHOWN: &str = "`[examples.unshown]` of xtask/expected.toml";

/// How an example names an item that has no method to call: a `match` on it, a type it is
/// annotated with, a `Result` it is the error of.
const NAME_IT: &str = "show it where a user meets it, in the lines a reader sees (not a `# ` \
                       line): a call, a `match` on it, `let receipt: Receipt = ..`, a \
                       `Result<_, ItsError>` a function returns";

/// Whether an example shows a thing to learn: yes; no, which `[examples.unshown]` may list with
/// why; or an example that is broken, a block that ran as no doctest or a link to nothing, which
/// fails listed or not.
enum Shown {
    Yes,
    No(String),
    Broken(String),
}

/// What a doc's `# Examples` section holds for an item.
enum Example {
    /// Runnable Rust blocks that all ran as doctests, one of which names the item when `names`.
    Ran { names: bool },
    /// A runnable Rust block, at this line, that ran as none.
    NotRun(usize),
    /// No runnable Rust block, or no section.
    None,
}

/// Where a line of a doc is: outside a code block, in a runnable Rust block of its examples, or in
/// another block.
enum Block {
    Outside,
    Runnable(Open),
    Other,
}

/// A runnable block as it is read: the line it opens at; whether a line a reader sees has named
/// the item, and whether the item's module has been seen (from the start, for a name no other
/// thing to learn has); and the `use` statement it is in the middle of.
struct Open {
    at: usize,
    named: bool,
    placed: bool,
    using: String,
}

impl Open {
    fn at(at: usize, sought: &Sought<'_>) -> Open {
        Open { at, named: false, placed: sought.module.is_none(), using: String::new() }
    }

    fn read(&mut self, line: &str, sought: &Sought<'_>) {
        self.named |= names(line, sought.name);
        let Some(module) = sought.module else { return };
        let line = line.trim_start();
        let line = line.strip_prefix("# ").unwrap_or(line);
        let code = line.split_once("//").map_or(line, |(code, _)| code).trim();
        self.placed |= has_path(code, module, sought.name);
        if self.using.is_empty() && !code.starts_with("use ") && !code.starts_with("pub use ") {
            return;
        }
        self.using.push_str(code);
        self.using.push(' ');
        if code.ends_with(';') {
            let statement = std::mem::take(&mut self.using);
            let from = brings(&statement, sought.name);
            self.placed |= from.is_some_and(|from| from.last().is_some_and(|last| last == module));
        }
    }

    /// Whether the block names the item.
    fn names(&self) -> bool {
        self.named && self.placed
    }
}

/// Whether `code` holds the path `module::name`, whole words at both ends.
fn has_path(code: &str, module: &str, name: &str) -> bool {
    let path = format!("{module}::{name}");
    let word = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(&path)
        .any(|(at, _)| !code[..at].ends_with(word) && !code[at + path.len()..].starts_with(word))
}

/// What the runnable Rust blocks of `doc`'s `# Examples` section show of what is `sought`. A block
/// names it when a line rustdoc shows (not one it hides, `# `), outside a `//` comment, holds its
/// name as a word, and the block places a name another thing has too in its module.
fn example(doc: &Doc, sought: &Sought<'_>, listed: &Listed) -> Example {
    let (mut in_examples, mut block, mut example) = (false, Block::Outside, Example::None);
    for (line, text) in &doc.lines {
        if let Some(info) = text.trim_start().strip_prefix("```") {
            match std::mem::replace(&mut block, Block::Outside) {
                Block::Runnable(open) => {
                    if !listed.ran_block(&doc.file, open.at) {
                        return Example::NotRun(open.at);
                    }
                    let names = open.names() || matches!(example, Example::Ran { names: true });
                    example = Example::Ran { names };
                }
                Block::Other => {}
                Block::Outside if in_examples && runnable(info) => {
                    block = Block::Runnable(Open::at(*line, sought));
                }
                Block::Outside => block = Block::Other,
            }
        } else if let Block::Runnable(open) = &mut block {
            open.read(text, sought);
        } else if matches!(block, Block::Outside)
            && let Some(heading) = text.strip_prefix("# ")
        {
            in_examples = heading == "Examples";
        }
    }
    example
}

/// Whether a block whose info string is `info` runs as a doctest that may pass: Rust that rustdoc
/// neither ignores nor only compiles, and not `compile_fail`.
fn runnable(info: &str) -> bool {
    let words = words(info.trim_start_matches('`'));
    is_rust(&words) && !words.contains(&"compile_fail") && !words.iter().any(|word| not_run(word))
}

/// Whether `line`, a line of a Rust block, shows `name` to a reader where it is used: rustdoc
/// hides a line that is `#` or starts with `# `, a `use` only brings a name in, and a `//`
/// comment is no code.
fn names(line: &str, name: &str) -> bool {
    let line = line.trim_start();
    if line == "#" || ["# ", "use ", "pub use "].iter().any(|start| line.starts_with(start)) {
        return false;
    }
    let code = line.split_once("//").map_or(line, |(code, _)| code);
    code.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|word| word == name)
}

/// Whether the example `doc` links to first, `[..](crate::module#examples)` or
/// `[..](crate::module::Item#examples)`, shows what is `sought`.
fn shared(doc: &Doc, sought: &Sought<'_>, listed: &Listed) -> Fallible<Shown> {
    let linked = doc.lines.iter().find_map(|(_, text)| {
        let (before, _) = text.split_once("#examples)")?;
        let (_, target) = before.rsplit_once("](")?;
        Some(target.to_string())
    });
    let Some(target) = linked else {
        return Ok(Shown::No(
            "its doc has no `# Examples` section with a runnable Rust block, and links to no \
             other's (`[..](crate::module#examples)`, `[..](crate::Item#examples)`)"
                .to_string(),
        ));
    };
    let (disambiguator, path) = target.split_once('@').unwrap_or(("", &target));
    let mut segments = path.split("::");
    if segments.next() != Some("crate") {
        return Ok(Shown::Broken(format!(
            "it links to {target}#examples: a shared example is linked to from the crate's root, \
             crate::module#examples"
        )));
    }
    let segments: Vec<&str> = segments.collect();
    let Some(linked) = linked_doc(disambiguator, &segments)? else {
        return Ok(Shown::Broken(format!(
            "it links to {target}#examples, which is no module or item"
        )));
    };
    Ok(match example(&linked, sought, listed) {
        Example::Ran { names: true } => Shown::Yes,
        Example::NotRun(line) => Shown::Broken(format!(
            "it links to {target}#examples, whose Rust block at line {line} ran as no doctest"
        )),
        Example::Ran { names: false } => Shown::No(match sought.module {
            None => format!(
                "it links to {target}#examples, whose blocks never name {}: {NAME_IT}",
                sought.name
            ),
            Some(module) => format!(
                "it links to {target}#examples, whose blocks never name {name} in {module}: \
                 another thing to learn is {name} too, so a block that names it holds the path \
                 `{module}::{name}` or a `use` that brings {name} from {module}",
                name = sought.name
            ),
        }),
        Example::None => Shown::Broken(format!(
            "it links to {target}#examples, which has no runnable Rust block"
        )),
    })
}
