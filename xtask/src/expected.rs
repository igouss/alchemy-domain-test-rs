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
        self.at(keys).as_integer().ok_or_else(|| format!("{PATH}: no {}", keys.join(".")).into())
    }

    /// The texts of the table at `keys`, its path, by their keys: missing, or holding what is not
    /// text, it fails the check.
    pub(crate) fn reasons(&self, keys: &[&str]) -> Fallible<BTreeMap<String, String>> {
        let table = self.at(keys).as_table_like();
        let table = table.ok_or_else(|| format!("{PATH}: no [{}]", keys.join(".")))?;
        let texts = table.iter().map(|(name, value)| {
            let text = value.as_str().map(|text| (name.to_string(), text.to_string()));
            text.ok_or_else(|| format!("{PATH}: {}.{name} is no text", keys.join(".")))
        });
        Ok(texts.collect::<Result<_, _>>()?)
    }

    /// The item at `keys`, a table's path then its key: `Item::None` when there is none.
    fn at(&self, keys: &[&str]) -> &Item {
        keys.iter().fold(self.doc.as_item(), |item, key| item.get(key).unwrap_or(&Item::None))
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
