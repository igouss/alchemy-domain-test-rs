//! The public API of each published crate, as `cargo public-api` lists it with its default
//! features, and the lines each of its optional features adds to it, checked in under
//! `xtask/public-api/`, their sizes pinned in `xtask/expected.toml`: a change to the API is a
//! change to its snapshot and to its pins, in the same commit.

mod growth;
mod homes;

use crate::expected::{self, Expected};
use crate::outcome::Outcome;
use crate::process::{cargo, read};
use crate::reach;
use crate::rules::Found;
use crate::{Fallible, root, say};
use homes::{homes, prelude};
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;

/// A published crate, its optional features, and whether its things to learn are pinned: the
/// main crate's are, the number the hill-climb lowers, with its root tier, which its prelude
/// holds. The derive's macros are learned where the main crate re-exports them, and counted there.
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
    placed(krate, krate.name, &default, found);
    let learn = |listing: &str| krate.teaches.then(|| things_to_learn(listing));
    let root = krate.teaches.then(|| at_root(&default));
    let lines = measured(&default);
    let size = Size { learn: learn(&default), root, lines, added: false };
    let mut features = Vec::new();
    for feature in krate.features {
        let name = format!("{}+{feature}", krate.name);
        let with = listed(krate.name, Some(feature))?;
        placed(krate, &name, &with, found);
        match added(&with, &default) {
            Ok(adds) => {
                let learn = (learn(&with).zip(size.learn))
                    .map(|(with, without)| with.saturating_sub(without));
                let lines = measured(&with).saturating_sub(lines);
                features.push((name, adds, Size { learn, root: None, lines, added: true }));
            }
            Err(line) => found.push(format!("{name}: it takes {line:?} out of the default API")),
        }
    }
    let mut listings = vec![(krate.name.to_string(), default, size)];
    listings.extend(features);
    Ok(listings)
}

/// Where `listing`, a listing of `krate`, puts what it lists: each path it names nameable, each
/// item at one home, and, for a crate with a root tier, the root's items in its prelude.
fn placed(krate: &Published, name: &str, listing: &str, found: &mut Found) {
    unnamed(name, listing, found);
    homes(name, listing, found);
    if krate.teaches {
        prelude(name, listing, found);
    }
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
    let mut every = String::new();
    for krate in &CRATES {
        for (name, now, size) in listings(krate, &mut found)? {
            found.extend(difference(&name, &now)?);
            every.push_str(&now);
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
    growth::check(&every, &mut found)?;
    let verdict =
        if found.is_empty() { "as pinned".to_string() } else { format!("{} found", found.len()) };
    let mut outcome =
        Outcome::of(found.is_empty(), format!("{}; {verdict} (SOUND)", sizes.join(", ")));
    outcome.problems = found;
    Ok(outcome)
}

/// What a listing measures: its things to learn and those at the crate's root, when they are
/// pinned, and its lines ([`measured`]); for a feature's, the things and lines it adds.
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
/// macro a module of the crate declares or re-exports, the prelude's left out: it holds the
/// root's, which are learned there. A re-export with a trait's name in the
/// trait's module is its derive, learned with the trait. Methods, fields, variants, associated
/// items and impls are a type's, not things of their own.
fn things_to_learn(listing: &str) -> usize {
    taught(listing).len()
}

/// Each thing to learn of the main crate with its default features and with `prove`, as its
/// snapshots list it: its kind and its path.
pub(crate) fn learned() -> Fallible<Vec<(String, String)>> {
    let mut listing = String::new();
    for name in ["alchemy-domain-test", "alchemy-domain-test+prove"] {
        listing.push_str(&std::fs::read_to_string(snapshot(name)?)?);
    }
    Ok(taught(&listing).into_iter().map(|(kind, path)| (kind.to_string(), path)).collect())
}

/// The root tier: the things to learn the crate's root itself holds, what its prelude brings.
fn at_root(listing: &str) -> usize {
    taught(listing).iter().filter(|(_, path)| path.matches("::").count() == 1).count()
}

/// The kind and the path of each thing to learn `listing` holds.
fn taught(listing: &str) -> Vec<(&str, String)> {
    let items: Vec<(&str, String)> = listing.lines().filter_map(item).collect();
    let paths_of = |kind: &str| -> HashSet<&str> {
        items.iter().filter(|(k, _)| *k == kind).map(|(_, path)| path.as_str()).collect()
    };
    let (modules, traits) = (paths_of("mod"), paths_of("trait"));
    let taught = items.iter().filter(|(kind, path)| {
        let Some((parent, _)) = path.rsplit_once("::") else { return false };
        let derive = *kind == "use" && traits.contains(path.as_str());
        TAUGHT.contains(kind) && modules.contains(parent) && !derive && !in_prelude(path)
    });
    taught.map(|(kind, path)| (*kind, path.clone())).collect()
}

/// The lines of `listing` that measure the API: all but the prelude's (its items, and their
/// members and impls), which repeat the root's.
fn measured(listing: &str) -> usize {
    let items = || listing.lines().filter_map(item);
    let modules: HashSet<String> =
        items().filter(|(kind, _)| *kind == "mod").map(|(_, path)| path).collect();
    let mut in_the_prelude = false;
    let measured = listing.lines().filter(|line| {
        if let Some((_, path)) = item(line)
            && (modules.contains(&path)
                || path.rsplit_once("::").is_some_and(|(parent, _)| modules.contains(parent)))
        {
            in_the_prelude = in_prelude(&path);
        }
        !in_the_prelude
    });
    measured.count()
}

/// Whether `path` is in the crate's prelude.
fn in_prelude(path: &str) -> bool {
    path.split("::").nth(1) == Some("prelude")
}

/// The kinds of item a module holds that are things to learn.
pub(crate) const TAUGHT: [&str; 8] =
    ["struct", "enum", "union", "trait", "type", "fn", "macro", "use"];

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
    use super::{at_root, measured, things_to_learn};

    /// A root, a module, and a prelude that holds the root's items again.
    const LISTING: &str = "\
pub mod a
pub mod a::aggregate
pub mod a::prelude
pub struct a::Ref
pub a::Ref::key: u64
pub trait a::Message
pub use a::Message
pub macro a::rule!
pub struct a::aggregate::Slot
pub struct a::prelude::Ref
pub a::prelude::Ref::key: u64
pub trait a::prelude::Message
pub use a::prelude::Message
pub macro a::prelude::rule!
";

    #[test]
    fn the_root_tier_is_what_the_root_holds_a_derive_counted_with_its_trait_the_prelude_not_again()
    {
        assert_eq!((things_to_learn(LISTING), at_root(LISTING)), (4, 3));
    }

    #[test]
    fn the_prelude_s_lines_do_not_measure_the_api() {
        assert_eq!(measured(LISTING), 8);
    }
}
