//! The public API of each published crate, as `cargo public-api` lists it, checked in under
//! `xtask/public-api/`, its size pinned in `xtask/expected.toml`: a change to the API is a change
//! to its snapshot and to its pins, in the same commit.

use crate::expected::{self, Expected};
use crate::gates::Outcome;
use crate::process::{cargo, read};
use crate::rules::Found;
use crate::{Fallible, root, say};
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;

/// A published crate, and whether its things to learn are pinned: the main crate's are, the
/// number the hill-climb lowers. The derive's macros are learned where the main crate
/// re-exports them, and counted there; prove's three types are not counted.
struct Published {
    name: &'static str,
    teaches: bool,
}

const CRATES: [Published; 3] = [
    Published { name: "alchemy-domain-test", teaches: true },
    Published { name: "alchemy-domain-derive", teaches: false },
    Published { name: "alchemy-domain-prove", teaches: false },
];

fn snapshot(krate: &str) -> Fallible<PathBuf> {
    Ok(root()?.join("xtask/public-api").join(format!("{krate}.txt")))
}

/// The crate's public API now. Blanket implementations (`impl<T> Any for T`) and auto trait
/// implementations (`Send`, `Unpin`) are left out: they would be most of each snapshot.
fn listed(krate: &str) -> Fallible<String> {
    let omit = "--omit=blanket-impls,auto-trait-impls";
    read(cargo(["public-api", "--package", krate, omit, "--color", "never"])?)
}

/// `cargo xtask public-api`, and the gate's check: every crate's API is its snapshot, and its
/// things to learn and its lines are their pins.
pub(crate) fn check() -> Fallible<Outcome> {
    let expected = Expected::read()?;
    let mut found = Found::new();
    let mut sizes = Vec::new();
    for krate in &CRATES {
        let now = listed(krate.name)?;
        found.extend(difference(krate.name, &now)?);
        let size = Size::of(krate, &now);
        for (key, what, count) in size.numbers() {
            let pinned = expected.count(&["public-api", krate.name, key])?;
            if i64::try_from(count)? != pinned {
                found.push(format!(
                    "public-api: {what} is {count}, pinned {pinned}: a change to the API changes \
                     xtask/public-api/{}.txt and its pins in {}, in the same commit",
                    krate.name,
                    expected::PATH,
                ));
            }
        }
        sizes.push(format!("{} {size}", krate.name));
    }
    let verdict =
        if found.is_empty() { "as pinned".to_string() } else { format!("{} found", found.len()) };
    let mut outcome =
        Outcome::of(found.is_empty(), format!("{}; {verdict} (SOUND)", sizes.join(", ")));
    outcome.problems = found;
    Ok(outcome)
}

/// What a crate's listing measures: its things to learn, when they are pinned, and its lines.
struct Size {
    learn: Option<usize>,
    lines: usize,
}

impl Size {
    fn of(krate: &Published, listing: &str) -> Size {
        let learn = krate.teaches.then(|| things_to_learn(listing));
        Size { learn, lines: listing.lines().count() }
    }

    /// Each number: its key in the crate's table of pins, what it is called, and its value.
    fn numbers(&self) -> impl Iterator<Item = (&'static str, &'static str, usize)> {
        let learn = self.learn.map(|learn| ("learn", "things to learn", learn));
        learn.into_iter().chain([("lines", "the line count", self.lines)])
    }
}

/// `teaches 364 things, 5673 lines`, or `13 lines`.
impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(learn) = self.learn {
            write!(f, "teaches {learn} things, ")?;
        }
        write!(f, "{} lines", self.lines)
    }
}

/// Whether the crate's API `now` is not its snapshot's, said with its first line that differs.
fn difference(krate: &str, now: &str) -> Fallible<Option<String>> {
    let path = snapshot(krate)?;
    let Ok(kept) = std::fs::read_to_string(&path) else {
        return Ok(Some(format!("{krate}: no snapshot at {}", path.display())));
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
        "{krate} differs from its snapshot: {shown}; cargo xtask public-api --update rewrites it"
    )))
}

/// The things a listing teaches: one per struct, enum, union, trait, type alias, function and
/// macro a module of the crate declares or re-exports, the prelude's left out. A re-export with a
/// trait's name in the trait's module is its derive, learned with the trait. Methods, fields,
/// variants, associated items and impls are a type's, not things of their own.
fn things_to_learn(listing: &str) -> usize {
    let items: Vec<(&str, String)> = listing.lines().filter_map(item).collect();
    let paths_of = |kind: &str| -> HashSet<&str> {
        items.iter().filter(|(k, _)| *k == kind).map(|(_, path)| path.as_str()).collect()
    };
    let (modules, traits) = (paths_of("mod"), paths_of("trait"));
    let taught = items.iter().filter(|(kind, path)| {
        let Some((parent, _)) = path.rsplit_once("::") else { return false };
        let in_prelude = parent.split("::").nth(1) == Some("prelude");
        let derive = *kind == "use" && traits.contains(path.as_str());
        TAUGHT.contains(kind) && modules.contains(parent) && !in_prelude && !derive
    });
    taught.count()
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

/// `cargo xtask public-api --update`: writes each crate's API as its snapshot, and says its size.
/// The pins are not written: a change to them is made by hand, and seen.
pub(crate) fn update() -> Fallible<bool> {
    for krate in &CRATES {
        let path = snapshot(krate.name)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let now = listed(krate.name)?;
        std::fs::write(&path, &now)?;
        say(format!(
            "public-api: wrote {}: {} {}; its pins in {} are edited by hand",
            path.display(),
            krate.name,
            Size::of(krate, &now),
            expected::PATH
        ))?;
    }
    Ok(true)
}
