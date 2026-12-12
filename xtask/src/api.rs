//! The public API of each published crate, as `cargo public-api` lists it, checked in under
//! `xtask/public-api/`: a change to it is a change to its snapshot, in the same commit.

use crate::process::{cargo, read};
use crate::rules::Found;
use crate::{Fallible, root, say};
use std::path::PathBuf;

const CRATES: [&str; 3] = ["alchemy-domain-test", "alchemy-domain-derive", "alchemy-domain-prove"];

fn snapshot(krate: &str) -> Fallible<PathBuf> {
    Ok(root()?.join("xtask/public-api").join(format!("{krate}.txt")))
}

/// The crate's public API now. Blanket implementations (`impl<T> Any for T`) and auto trait
/// implementations (`Send`, `Unpin`) are left out: they would be most of each snapshot.
fn listed(krate: &str) -> Fallible<String> {
    let omit = "--omit=blanket-impls,auto-trait-impls";
    read(cargo(["public-api", "--package", krate, omit, "--color", "never"])?)
}

/// Each crate whose API is not its snapshot's, with its first line that differs.
pub(crate) fn differences() -> Fallible<Found> {
    let mut found = Found::new();
    for krate in CRATES {
        let now = listed(krate)?;
        let path = snapshot(krate)?;
        let Ok(kept) = std::fs::read_to_string(&path) else {
            found.push(format!("{krate}: no snapshot at {}", path.display()));
            continue;
        };
        if now != kept {
            let shown = match now.lines().zip(kept.lines()).find(|(now, kept)| now != kept) {
                Some((now, kept)) => format!("now {now:?}, the snapshot {kept:?}"),
                None => format!(
                    "{} lines now, {} in the snapshot",
                    now.lines().count(),
                    kept.lines().count()
                ),
            };
            found.push(format!("{krate} differs from its snapshot: {shown}"));
        }
    }
    Ok(found)
}

/// `cargo xtask public-api`: whether every crate's API is its snapshot's.
pub(crate) fn check() -> Fallible<bool> {
    let found = differences()?;
    for problem in &found {
        say(problem)?;
    }
    say(if found.is_empty() {
        "public-api: every snapshot holds"
    } else {
        "public-api: run cargo xtask public-api --update, and commit the snapshots"
    })?;
    Ok(found.is_empty())
}

/// `cargo xtask public-api --update`: writes each crate's API as its snapshot.
pub(crate) fn update() -> Fallible<bool> {
    for krate in CRATES {
        let path = snapshot(krate)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, listed(krate)?)?;
        say(format!("public-api: wrote {}", path.display()))?;
    }
    Ok(true)
}
