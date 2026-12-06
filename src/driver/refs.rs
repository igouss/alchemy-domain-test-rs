//! How a command and a query are named as they cross a driver.

use crate::aggregate::Command;
use crate::dynamic::{Key, Name};
use crate::query::Query;
use std::fmt;

/// A command as a driver is sent it: a typed one by its Rust type (its
/// [`Command::NAME`] names it in reports), one of a system defined at run
/// time by its name. Two refs are equal when they name the same command.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct CommandRef {
    pub(crate) key: Key,
    pub(crate) name: Name,
}

impl CommandRef {
    /// The command `C`.
    #[must_use]
    pub fn of<C: Command>() -> CommandRef {
        CommandRef {
            key: Key::of::<C>(),
            name: Name::of_static(C::NAME),
        }
    }

    /// The command named `name` of a system defined at run time (a
    /// [`ModelSpec`](crate::dynamic::ModelSpec)'s, found by its tag): never a typed one.
    pub fn named(name: impl Into<Name>) -> CommandRef {
        let name = name.into();
        CommandRef {
            key: Key::Named(name.clone()),
            name,
        }
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// Whether it is the command `C`.
    #[must_use]
    pub fn is<C: Command>(&self) -> bool {
        self.key == Key::of::<C>()
    }
}

/// As its name: `AddTodo`.
impl fmt::Debug for CommandRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// A query as a driver is asked it: a typed one by its Rust type (its
/// [`Query::NAME`] names it in reports), one of a system defined at run
/// time by its name. Its input is a value of its own: two queries may take
/// the same input type, so the input does not name the query.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct QueryRef {
    pub(crate) key: Key,
    pub(crate) name: Name,
}

impl QueryRef {
    /// The query `Q`.
    #[must_use]
    pub fn of<Q: Query>() -> QueryRef {
        QueryRef {
            key: Key::of::<Q>(),
            name: Name::of_static(Q::NAME),
        }
    }

    /// The query named `name` of a system defined at run time: never a typed one.
    pub fn named(name: impl Into<Name>) -> QueryRef {
        let name = name.into();
        QueryRef {
            key: Key::Named(name.clone()),
            name,
        }
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// Whether it is the query `Q`.
    #[must_use]
    pub fn is<Q: Query>(&self) -> bool {
        self.key == Key::of::<Q>()
    }
}

/// As its name: `Titles`.
impl fmt::Debug for QueryRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}
