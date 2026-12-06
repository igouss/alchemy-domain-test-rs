use super::{Counts, Todo};

/// Where the service keeps its todos: a table, as a repository over a
/// database would be. Each session has an empty one.
pub trait TodoStore: Default {
    /// The todo of this id, if there is one.
    fn get(&self, id: &str) -> Option<Todo>;

    /// Write a todo, new or changed.
    fn put(&mut self, todo: Todo);

    /// Remove the todo of this id: it, if there was one.
    fn delete(&mut self, id: &str) -> Option<Todo>;

    /// Up to `take` todos after the id `after` (from the first without
    /// one), by id, and whether more follow.
    fn after(&self, after: Option<&str>, take: usize) -> (Vec<Todo>, bool);

    /// How many todos are open, and how many done.
    fn counts(&self) -> Counts;
}
