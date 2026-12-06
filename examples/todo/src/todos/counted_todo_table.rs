use super::{Counts, Todo, TodoStore, TodoTable};

/// The todos in a [`TodoTable`], with their counts kept in columns of their
/// own, as a table that a dashboard reads often would keep them: each
/// write moves the counts, so reading them counts nothing.
///
/// It moves them wrong. `put` takes a done todo for one being completed,
/// so writing a todo that is already done (completing it again) moves one
/// more from open to done: the counts drift from the rows, and `open`
/// goes below zero.
#[derive(Debug, Default)]
pub struct CountedTodoTable {
    rows: TodoTable,
    open: i64,
    done: i64,
}

impl TodoStore for CountedTodoTable {
    fn get(&self, id: &str) -> Option<Todo> {
        self.rows.get(id)
    }

    fn put(&mut self, todo: Todo) {
        if todo.done {
            self.open -= 1;
            self.done += 1;
        } else if self.rows.get(&todo.id).is_none() {
            self.open += 1;
        }
        self.rows.put(todo);
    }

    fn delete(&mut self, id: &str) -> Option<Todo> {
        let removed = self.rows.delete(id)?;
        if removed.done {
            self.done -= 1;
        } else {
            self.open -= 1;
        }
        Some(removed)
    }

    fn after(&self, after: Option<&str>, take: usize) -> (Vec<Todo>, bool) {
        self.rows.after(after, take)
    }

    fn counts(&self) -> Counts {
        Counts {
            open: self.open,
            done: self.done,
        }
    }
}
