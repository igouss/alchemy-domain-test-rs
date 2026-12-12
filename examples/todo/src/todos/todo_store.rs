use super::{Counts, Todo};
use std::fmt;

/// Where the service keeps its todos: a table, as a repository over a
/// database would be. Each session opens an empty one, of the kind its
/// [`Storage`](crate::Storage) says.
pub trait TodoStore: fmt::Debug {
    /// The todo of id `id`, if the store keeps one.
    fn get(&self, id: &str) -> Option<Todo>;

    /// Write a todo, new or changed.
    fn put(&mut self, todo: Todo);

    /// Remove the todo of id `id`: the todo removed, or `None` if there was none.
    fn delete(&mut self, id: &str) -> Option<Todo>;

    /// Up to `take` todos after the id `after` (from the first without
    /// one), by id, and whether more follow.
    fn after(&self, after: Option<&str>, take: usize) -> (Vec<Todo>, bool);

    /// How many todos are open, and how many done.
    fn counts(&self) -> Counts;
}
