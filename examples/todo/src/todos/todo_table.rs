use super::{Counts, Todo, TodoStore};
use std::collections::BTreeMap;

/// The todos in a map by id, as a table holds rows: counted when asked.
#[derive(Debug, Default)]
pub struct TodoTable {
    rows: BTreeMap<String, Todo>,
}

impl TodoStore for TodoTable {
    fn get(&self, id: &str) -> Option<Todo> {
        self.rows.get(id).cloned()
    }

    fn put(&mut self, todo: Todo) {
        self.rows.insert(todo.id.clone(), todo);
    }

    fn delete(&mut self, id: &str) -> Option<Todo> {
        self.rows.remove(id)
    }

    fn after(&self, after: Option<&str>, take: usize) -> (Vec<Todo>, bool) {
        let mut rows =
            (self.rows.values()).filter(|todo| after.is_none_or(|after| todo.id.as_str() > after));
        let page: Vec<Todo> = rows.by_ref().take(take).cloned().collect();
        (page, rows.next().is_some())
    }

    fn counts(&self) -> Counts {
        let done = self.rows.values().filter(|todo| todo.done).count();
        let open = self.rows.len() - done;
        Counts {
            open: i64::try_from(open).unwrap_or(i64::MAX),
            done: i64::try_from(done).unwrap_or(i64::MAX),
        }
    }
}
