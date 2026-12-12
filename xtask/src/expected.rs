//! `xtask/expected.toml`: the numbers the gate holds a run to, exactly. A change to one is a
//! change to that file, written by hand, in the same commit.

use crate::{Fallible, root};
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
}

/// Where it is, from the workspace's root.
pub(crate) const PATH: &str = "xtask/expected.toml";
