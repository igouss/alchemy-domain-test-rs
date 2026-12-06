use super::{Counts, Todo, TodoStore};
use std::collections::BTreeMap;

/// The todos in a map by id, with their counts kept in columns of their
/// own, as a table that a dashboard reads often would keep them: each
/// write moves the counts, so reading them counts nothing.
///
/// It moves them wrong. `put` takes a done todo for one being completed,
/// so writing a todo that is already done (completing it again) moves one
/// more from open to done: the counts drift from the rows, and `open`
/// goes below zero.
#[derive(Default)]
pub struct CountedTodoTable {
    rows: BTreeMap<String, Todo>,
    open: i64,
    done: i64,
}

impl TodoStore for CountedTodoTable {
    fn get(&self, id: &str) -> Option<Todo> {
        self.rows.get(id).cloned()
    }

    fn put(&mut self, todo: Todo) {
        if todo.done {
            self.open -= 1;
            self.done += 1;
        } else if !self.rows.contains_key(&todo.id) {
            self.open += 1;
        }
        self.rows.insert(todo.id.clone(), todo);
    }

    fn delete(&mut self, id: &str) -> Option<Todo> {
        let removed = self.rows.remove(id)?;
        if removed.done {
            self.done -= 1;
        } else {
            self.open -= 1;
        }
        Some(removed)
    }

    fn after(&self, after: Option<&str>, take: usize) -> (Vec<Todo>, bool) {
        let mut rows =
            (self.rows.values()).filter(|todo| after.is_none_or(|after| todo.id.as_str() > after));
        let page: Vec<Todo> = rows.by_ref().take(take).cloned().collect();
        (page, rows.next().is_some())
    }

    fn counts(&self) -> Counts {
        Counts {
            open: self.open,
            done: self.done,
        }
    }
}
