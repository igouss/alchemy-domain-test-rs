//! Where a listing's items are public: each at one home, and the crate's prelude, which re-exports
//! its root's items for a user to glob, exactly what its root holds.

use super::{TAUGHT, in_prelude, item};
use crate::rules::Found;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Each item `listing` holds at two public paths, the prelude's left out: an item has one home.
/// A re-export is listed as an item of its own, its fields and variants under its own path and
/// the rest under its home's: two items of one name whose lines are the same, each path of that
/// name read as the name alone, are one.
pub(super) fn homes(name: &str, listing: &str, found: &mut Found) {
    let modules: HashSet<String> = listing
        .lines()
        .filter_map(item)
        .filter(|(kind, _)| *kind == "mod")
        .map(|(_, p)| p)
        .collect();
    let mut items: Vec<(String, Vec<&str>)> = Vec::new();
    for line in listing.lines() {
        match item(line) {
            Some((kind, path))
                if kind == "mod"
                    || path
                        .rsplit_once("::")
                        .is_some_and(|(parent, _)| modules.contains(parent)) =>
            {
                items.push((path, vec![line]));
            }
            _ => items.last_mut().into_iter().for_each(|(_, lines)| lines.push(line)),
        }
    }
    let mut homes: HashMap<Vec<String>, &str> = HashMap::new();
    for (path, lines) in &items {
        let kind = lines.first().and_then(|line| item(line)).map(|(kind, _)| kind);
        if in_prelude(path) || !kind.is_some_and(|kind| TAUGHT.contains(&kind) && kind != "use") {
            continue;
        }
        let named = short(path);
        let paths: Vec<&str> = items
            .iter()
            .map(|(path, _)| path.as_str())
            .filter(|path| short(path) == named)
            .collect();
        let read: Vec<String> = (lines.iter())
            .map(|line| {
                paths.iter().fold(line.to_string(), |line, path| named_as(&line, path, named))
            })
            .collect();
        match homes.get(&read) {
            Some(home) => found
                .push(format!("{name}: {named} is public at {home} and {path}: give it one home")),
            None => {
                homes.insert(read, path);
            }
        }
    }
}

/// `line` with each whole occurrence of `path` read as `name`.
fn named_as(line: &str, path: &str, name: &str) -> String {
    let (mut read, mut rest) = (String::new(), line);
    while let Some(at) = rest.find(path) {
        let after = &rest[at + path.len()..];
        let whole = !after.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        read.push_str(&rest[..at]);
        read.push_str(if whole { name } else { path });
        rest = after;
    }
    read.push_str(rest);
    read
}

/// The last segment of a path: an item's name.
fn short(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// Each item the prelude of `name`'s crate holds and its root does not, and each the root holds
/// and the prelude does not: a glob of the prelude brings what the root holds, and no module.
pub(super) fn prelude(name: &str, listing: &str, found: &mut Found) {
    let krate = name.split('+').next().unwrap_or(name).replace('-', "_");
    let prelude = format!("{krate}::prelude");
    let held = |module: &str| -> BTreeSet<(&str, String)> {
        (listing.lines().filter_map(item))
            .filter(|(kind, path)| {
                let parent = path.rsplit_once("::").map(|(parent, _)| parent);
                parent == Some(module) && (module == prelude || *kind != "mod")
            })
            .map(|(kind, path)| (kind, short(&path).to_string()))
            .collect()
    };
    let (root, prelude) = (held(&krate), held(&prelude));
    let lacking = [
        ("the prelude", "the root", &prelude, &root),
        ("the root", "the prelude", &root, &prelude),
    ];
    for (holder, lacker, holds, lacks) in lacking {
        for (kind, named) in holds.difference(lacks) {
            found.push(format!(
                "{name}: {holder} holds {kind} {named} and {lacker} does not: the prelude is the \
                 root, for globbing"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{homes, prelude};
    use crate::rules::Found;

    const LISTING: &str = "\
pub mod a
pub mod a::effects
pub mod a::host
pub mod a::model
pub mod a::telemetry
pub struct a::effects::Due
pub a::effects::Due::at: u64
impl a::effects::Due
pub fn a::effects::Due::after(u64) -> a::effects::Due
pub struct a::host::Due
pub a::host::Due::at: u64
impl a::effects::Due
pub fn a::effects::Due::after(u64) -> a::effects::Due
pub enum a::model::Decider
pub a::model::Decider::Aggregate
pub enum a::telemetry::Decider
pub a::telemetry::Decider::Decision
";

    #[test]
    fn an_item_at_two_paths_has_two_homes_and_two_items_of_one_name_do_not() {
        let mut found = Found::new();
        homes("a", LISTING, &mut found);
        assert_eq!(
            found,
            ["a: Due is public at a::effects::Due and a::host::Due: give it one home".to_string()]
        );
    }

    /// A root item a module re-exports as well: `pub use crate::Ref` in `a::aggregate`.
    const ROOT_AND_MODULE: &str = "\
pub mod a
pub mod a::aggregate
pub struct a::Ref
pub a::Ref::key: u64
pub struct a::aggregate::Ref
pub a::aggregate::Ref::key: u64
pub trait a::Message
pub use a::Message
pub macro a::rule!
";

    #[test]
    fn a_root_item_a_module_holds_too_has_two_homes() {
        let mut found = Found::new();
        homes("a", ROOT_AND_MODULE, &mut found);
        assert_eq!(
            found,
            ["a: Ref is public at a::Ref and a::aggregate::Ref: give it one home".to_string()]
        );
    }

    /// A prelude that holds the module `story`, not the derive `Message`; and every item it shares
    /// with the root at two paths.
    const PRELUDE: &str = "\
pub mod a
pub mod a::prelude
pub mod a::prelude::story
pub mod a::story
pub struct a::Story
pub a::Story::steps: u64
pub use a::story
pub trait a::Message
pub use a::Message
pub struct a::prelude::Story
pub a::prelude::Story::steps: u64
pub use a::prelude::story
pub trait a::prelude::Message
";

    #[test]
    fn the_prelude_holds_what_the_root_holds_and_nothing_else_at_a_second_home_of_its_own() {
        let mut found = Found::new();
        homes("a", PRELUDE, &mut found);
        prelude("a", PRELUDE, &mut found);
        assert_eq!(
            found,
            [
                "a: the prelude holds mod story and the root does not: the prelude is the root, for \
                 globbing",
                "a: the root holds use Message and the prelude does not: the prelude is the root, for \
                 globbing",
            ]
        );
    }
}
