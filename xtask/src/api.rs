//! The public API of each published crate, as `cargo public-api` lists it with its default
//! features, and the lines each of its optional features adds to it, checked in under
//! `xtask/public-api/`, their sizes pinned in `xtask/expected.toml`: a change to the API is a
//! change to its snapshot and to its pins, in the same commit.

use crate::expected::{self, Expected};
use crate::gates::Outcome;
use crate::process::{cargo, read};
use crate::reach;
use crate::rules::Found;
use crate::{Fallible, root, say};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;

/// A published crate, its optional features, and whether its things to learn are pinned: the
/// main crate's are, the number the hill-climb lowers. The derive's macros are learned where the
/// main crate re-exports them, and counted there.
struct Published {
    name: &'static str,
    features: &'static [&'static str],
    teaches: bool,
}

const CRATES: [Published; 2] = [
    Published { name: "alchemy-domain-test", features: &["prove", "wasm"], teaches: true },
    Published { name: "alchemy-domain-derive", features: &[], teaches: false },
];

/// A listing's snapshot: `<crate>.txt` for a crate's default features, `<crate>+<feature>.txt`
/// for what a feature adds. Its pins are under the same name.
fn snapshot(listing: &str) -> Fallible<PathBuf> {
    Ok(root()?.join("xtask/public-api").join(format!("{listing}.txt")))
}

/// The crate's public API now, with its default features and `feature`. Blanket implementations
/// (`impl<T> Any for T`) and auto trait implementations (`Send`, `Unpin`) are left out: they
/// would be most of each snapshot.
fn listed(krate: &str, feature: Option<&str>) -> Fallible<String> {
    let omit = "--omit=blanket-impls,auto-trait-impls";
    let mut public_api = cargo(["public-api", "--package", krate, omit, "--color", "never"])?;
    public_api.args(feature.iter().flat_map(|feature| ["--features", feature]));
    read(public_api)
}

/// Each listing of a crate: its name, what it lists now, and its size. The first is the crate's
/// default features'; then, for each feature, the lines it adds to that. A feature only adds to
/// the API: one that takes a line out is a problem, and has no listing.
fn listings(krate: &Published, found: &mut Found) -> Fallible<Vec<(String, String, Size)>> {
    let default = listed(krate.name, None)?;
    unnamed(krate.name, &default, found);
    homes(krate.name, &default, found);
    let learn = |listing: &str| krate.teaches.then(|| things_to_learn(listing));
    let root = krate.teaches.then(|| at_root(&default));
    let size = Size { learn: learn(&default), root, lines: default.lines().count(), added: false };
    let mut features = Vec::new();
    for feature in krate.features {
        let name = format!("{}+{feature}", krate.name);
        let with = listed(krate.name, Some(feature))?;
        unnamed(&name, &with, found);
        homes(&name, &with, found);
        match added(&with, &default) {
            Ok(adds) => {
                let learn = (learn(&with).zip(size.learn))
                    .map(|(with, without)| with.saturating_sub(without));
                let lines = adds.lines().count();
                features.push((name, adds, Size { learn, root: None, lines, added: true }));
            }
            Err(line) => found.push(format!("{name}: it takes {line:?} out of the default API")),
        }
    }
    let mut listings = vec![(krate.name.to_string(), default, size)];
    listings.extend(features);
    Ok(listings)
}

/// Each path `listing` names through a module that is not public: a user is handed what it
/// names, and can neither import it nor read its docs.
fn unnamed(name: &str, listing: &str, found: &mut Found) {
    let krate = name.split('+').next().unwrap_or(name);
    for (path, lines) in reach::unnameable(listing, krate) {
        found.push(format!(
            "{name}: {lines} line(s) name {path}, which is in no public module, nor in a listed \
             item"
        ));
    }
}

/// Each item `listing` holds at two public paths: an item has one home.
/// A re-export is listed as an item of its own, its fields and variants under its own path and
/// the rest under its home's: two items of one name whose lines are the same, each path of that
/// name read as the name alone, are one.
fn homes(name: &str, listing: &str, found: &mut Found) {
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
        if !kind.is_some_and(|kind| TAUGHT.contains(&kind) && kind != "use") {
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

/// The lines `with`, a listing with a feature on, adds to `without`, the default one, in order;
/// or the first line of `without` it lacks.
fn added<'a>(with: &str, without: &'a str) -> Result<String, &'a str> {
    let mut kept = without.lines().peekable();
    let mut added = String::new();
    for line in with.lines() {
        if kept.next_if_eq(&line).is_none() {
            added.push_str(line);
            added.push('\n');
        }
    }
    kept.next().map_or(Ok(added), Err)
}

/// `cargo xtask public-api`, and the gate's check: every listing is its snapshot, and its
/// things to learn and its lines are their pins.
pub(crate) fn check() -> Fallible<Outcome> {
    let expected = Expected::read()?;
    let mut found = Found::new();
    let mut sizes = Vec::new();
    for krate in &CRATES {
        for (name, now, size) in listings(krate, &mut found)? {
            found.extend(difference(&name, &now)?);
            for (key, what, count) in size.numbers() {
                let pinned = expected.count(&["public-api", &name, key])?;
                if i64::try_from(count)? != pinned {
                    found.push(format!(
                        "public-api: {what} of {name} is {count}, pinned {pinned}: a change to the \
                         API changes xtask/public-api/{name}.txt and its pins in {}, in the same \
                         commit",
                        expected::PATH,
                    ));
                }
            }
            sizes.push(format!("{name} {size}"));
        }
    }
    let verdict =
        if found.is_empty() { "as pinned".to_string() } else { format!("{} found", found.len()) };
    let mut outcome =
        Outcome::of(found.is_empty(), format!("{}; {verdict} (SOUND)", sizes.join(", ")));
    outcome.problems = found;
    Ok(outcome)
}

/// What a listing measures: its things to learn and those at the crate's root, when they are
/// pinned, and its lines; for a feature's, the things and lines it adds.
struct Size {
    learn: Option<usize>,
    root: Option<usize>,
    lines: usize,
    added: bool,
}

impl Size {
    /// Each number: its key in the crate's table of pins, what it is called, and its value.
    fn numbers(&self) -> impl Iterator<Item = (&'static str, &'static str, usize)> {
        let learn = self.learn.map(|learn| ("learn", "things to learn", learn));
        let root = self.root.map(|root| ("root", "the root tier", root));
        learn.into_iter().chain(root).chain([("lines", "the line count", self.lines)])
    }
}

/// `teaches 364 things, 31 at its root, 5673 lines`, `13 lines`, or a feature's `teaches 3 more
/// things, 42 more lines`.
impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let more = if self.added { " more" } else { "" };
        if let Some(learn) = self.learn {
            write!(f, "teaches {learn}{more} things, ")?;
        }
        if let Some(root) = self.root {
            write!(f, "{root} at its root, ")?;
        }
        write!(f, "{}{more} lines", self.lines)
    }
}

/// Whether the listing `now` is not its snapshot, said with its first line that differs.
fn difference(listing: &str, now: &str) -> Fallible<Option<String>> {
    let path = snapshot(listing)?;
    let Ok(kept) = std::fs::read_to_string(&path) else {
        return Ok(Some(format!("{listing}: no snapshot at {}", path.display())));
    };
    if now == kept {
        return Ok(None);
    }
    let shown = match now.lines().zip(kept.lines()).find(|(now, kept)| now != kept) {
        Some((now, kept)) => format!("now {now:?}, the snapshot {kept:?}"),
        None => {
            format!("{} lines now, {} in the snapshot", now.lines().count(), kept.lines().count())
        }
    };
    Ok(Some(format!(
        "{listing} differs from its snapshot: {shown}; cargo xtask public-api --update rewrites it"
    )))
}

/// The things a listing teaches: one per struct, enum, union, trait, type alias, function and
/// macro a module of the crate declares or re-exports. A re-export with a trait's name in the
/// trait's module is its derive, learned with the trait. Methods, fields, variants, associated
/// items and impls are a type's, not things of their own.
fn things_to_learn(listing: &str) -> usize {
    taught(listing).len()
}

/// The root tier: the things to learn the crate's root itself holds, what `use <crate>::*` brings.
fn at_root(listing: &str) -> usize {
    taught(listing).iter().filter(|path| path.matches("::").count() == 1).count()
}

/// The path of each thing to learn `listing` holds.
fn taught(listing: &str) -> Vec<String> {
    let items: Vec<(&str, String)> = listing.lines().filter_map(item).collect();
    let paths_of = |kind: &str| -> HashSet<&str> {
        items.iter().filter(|(k, _)| *k == kind).map(|(_, path)| path.as_str()).collect()
    };
    let (modules, traits) = (paths_of("mod"), paths_of("trait"));
    let taught = items.iter().filter(|(kind, path)| {
        let Some((parent, _)) = path.rsplit_once("::") else { return false };
        let derive = *kind == "use" && traits.contains(path.as_str());
        TAUGHT.contains(kind) && modules.contains(parent) && !derive
    });
    taught.map(|(_, path)| path.clone()).collect()
}

/// The kinds of item a module holds that are things to learn.
const TAUGHT: [&str; 8] = ["struct", "enum", "union", "trait", "type", "fn", "macro", "use"];

/// The words of a listed item's line before its path (`pub const async fn`, `pub proc macro`);
/// the last of them is its kind.
const QUALIFIERS: [&str; 16] = [
    "mod", "use", "struct", "enum", "union", "trait", "type", "fn", "macro", "const", "static",
    "async", "unsafe", "auto", "proc", "extern",
];

/// A line's kind of item and its path with no generic arguments, when it names an item: a field
/// or a variant (`pub` then a path) and an impl are not.
fn item(line: &str) -> Option<(&str, String)> {
    let mut rest = line;
    while let Some(attribute) = rest.strip_prefix("#[") {
        rest = attribute.split_once("] ")?.1;
    }
    let mut words = rest.strip_prefix("pub ")?;
    let mut kind = None;
    while let Some((word, after)) = words.split_once(' ') {
        if !QUALIFIERS.contains(&word) {
            break;
        }
        kind = Some(word);
        words = after;
    }
    Some((kind?, path(words)))
}

/// The path that starts `text`, its generic arguments dropped: it ends at a space or a `(`
/// outside them, and a trait's `:` or a macro's `!` is not part of it.
fn path(text: &str) -> String {
    let (mut depth, mut previous, mut path) = (0_usize, ' ', String::new());
    for c in text.chars() {
        match c {
            '<' => depth += 1,
            '>' if previous != '-' => depth = depth.saturating_sub(1),
            ' ' | '(' if depth == 0 => break,
            _ if depth == 0 => path.push(c),
            _ => {}
        }
        previous = c;
    }
    path.trim_end_matches([':', '!']).to_string()
}

/// `cargo xtask public-api --update`: writes each listing as its snapshot, and says its size.
/// The pins are not written: a change to them is made by hand, and seen. A feature that takes a
/// line out of the default API writes nothing.
pub(crate) fn update() -> Fallible<bool> {
    for krate in &CRATES {
        let mut found = Found::new();
        let listings = listings(krate, &mut found)?;
        if let Some(problem) = found.first() {
            return Err(problem.clone().into());
        }
        for (name, now, size) in listings {
            let path = snapshot(&name)?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, &now)?;
            say(format!(
                "public-api: wrote {}: {name} {size}; its pins in {} are edited by hand",
                path.display(),
                expected::PATH
            ))?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{at_root, homes, things_to_learn};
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

    #[test]
    fn the_root_tier_is_what_the_root_holds_a_derive_counted_with_its_trait() {
        assert_eq!((things_to_learn(ROOT_AND_MODULE), at_root(ROOT_AND_MODULE)), (4, 3));
    }
}
