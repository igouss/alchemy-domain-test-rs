//! `xtask/expected.toml`: the numbers the gate holds a run to. A change to one is a change to that
//! file, written by hand, in the same commit.

use crate::{Fallible, root};
use std::collections::BTreeMap;
use toml_edit::{DocumentMut, Item};

/// The file, read.
pub(crate) struct Expected {
    doc: DocumentMut,
}

impl Expected {
    pub(crate) fn read() -> Fallible<Expected> {
        let text = std::fs::read_to_string(root()?.join(PATH))?;
        Ok(Expected { doc: text.parse().map_err(|error| format!("{PATH}: {error}"))? })
    }

    /// The number at `keys`, a table's path then its key: missing, it fails the check.
    pub(crate) fn count(&self, keys: &[&str]) -> Fallible<i64> {
        let mut item = self.doc.as_item();
        for key in keys {
            item = item.get(key).unwrap_or(&Item::None);
        }
        item.as_integer().ok_or_else(|| format!("{PATH}: no {}", keys.join(".")).into())
    }

    /// The numbers of the table `key`, by their keys: a table that is missing, or a value that is
    /// not a number, fails the check.
    pub(crate) fn table(&self, key: &str) -> Fallible<BTreeMap<String, i64>> {
        let table = self.doc.get(key).and_then(Item::as_table_like);
        let table = table.ok_or_else(|| format!("{PATH}: no [{key}]"))?;
        let numbers = table.iter().map(|(name, value)| {
            let number = value.as_integer();
            number
                .map(|n| (name.to_string(), n))
                .ok_or_else(|| format!("{PATH}: {key}.{name} is no number"))
        });
        Ok(numbers.collect::<Result<_, _>>()?)
    }
}

/// Where it is, from the workspace's root.
pub(crate) const PATH: &str = "xtask/expected.toml";
