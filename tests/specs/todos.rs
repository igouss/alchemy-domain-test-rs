//! A todo list: a system with no events, declared as any system is, by
//! its commands and queries; and its drivers, sync and async.

use alchemy_domain_test::driver::HandlerDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageRequest, Take};
use std::collections::BTreeMap;
use std::future::ready;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct AddTodo {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AddRejection {
    AlreadyAdded,
    EmptyTitle,
}

impl Command for AddTodo {
    const NAME: &'static str = "AddTodo";
    type Rejection = AddRejection;
    type Reply = Todo;
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct CompleteTodo {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct NoSuchTodo {
    pub id: String,
}

impl Command for CompleteTodo {
    const NAME: &'static str = "CompleteTodo";
    type Rejection = NoSuchTodo;
    type Reply = Todo;
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Todo {
    pub id: String,
    pub title: String,
    pub done: bool,
    /// When it was added, by the system's clock.
    pub added: Timestamp,
}

/// One todo, by its id.
pub struct TodoById;

impl Query for TodoById {
    const NAME: &'static str = "TodoById";
    type Input = String;
    type Output = Todo;
    type Rejection = NoSuchTodo;
}

/// Every todo, a page at a time, by id.
pub struct Todos;

impl Query for Todos {
    const NAME: &'static str = "Todos";
    type Input = ();
    type Output = Page<Todo>;
    type Rejection = Never;
}

/// The todos, as a table holds them, and the clock the system reads.
pub struct TodoStore {
    todos: BTreeMap<String, Todo>,
    now: Timestamp,
}

impl Default for TodoStore {
    fn default() -> TodoStore {
        TodoStore {
            todos: BTreeMap::new(),
            now: super::at("2026-01-01"),
        }
    }
}

impl TodoStore {
    fn add(&mut self, add: AddTodo) -> Exit<Todo, AddRejection> {
        if add.title.is_empty() {
            return Exit::Failure(AddRejection::EmptyTitle);
        }
        if self.todos.contains_key(&add.id) {
            return Exit::Failure(AddRejection::AlreadyAdded);
        }
        let todo = Todo {
            id: add.id,
            title: add.title,
            done: false,
            added: self.now,
        };
        self.todos.insert(todo.id.clone(), todo.clone());
        Exit::Success(todo)
    }

    fn complete(&mut self, id: &str) -> Exit<Todo, NoSuchTodo> {
        match self.todos.get_mut(id) {
            Some(todo) => {
                todo.done = true;
                Exit::Success(todo.clone())
            }
            None => Exit::Failure(NoSuchTodo { id: id.to_string() }),
        }
    }

    fn by_id(&self, id: &str) -> Exit<Todo, NoSuchTodo> {
        self.todos.get(id).cloned().map_or_else(
            || Exit::Failure(NoSuchTodo { id: id.to_string() }),
            Exit::Success,
        )
    }

    fn page(&self, page: &PageRequest) -> Page<Todo> {
        let rows: Vec<&Todo> = (self.todos.values())
            .filter(|todo| page.after.as_ref().is_none_or(|after| todo.id > *after))
            .collect();
        let take = usize::try_from(page.take).unwrap_or(usize::MAX);
        let entries: Vec<Todo> = rows.iter().take(take).map(|todo| (*todo).clone()).collect();
        let cursor = (rows.len() > take)
            .then(|| entries.last().map(|todo| todo.id.clone()))
            .flatten();
        Page { entries, cursor }
    }

    fn set_clock(&mut self, at: Timestamp) -> Result<(), Defect> {
        if at < self.now {
            return Err(Defect::new("the todo list's clock only moves forward"));
        }
        self.now = at;
        Ok(())
    }
}

/// Two todos a page, three at most.
pub const TAKE: Take = Take { default: 2, max: 3 };

/// The todo list, its handlers plain functions.
pub fn todo_app() -> HandlerDriver<TodoStore> {
    DriverBuilder::new(TodoStore::default)
        .command::<AddTodo>(|store, add, _| store.add(add))
        .command::<CompleteTodo>(|store, complete, _| store.complete(&complete.id))
        .query::<TodoById>(|store, id, _| store.by_id(&id))
        .paged_query::<Todos>(TAKE, |store, (), page, _| Exit::Success(store.page(page)))
        .clock(TodoStore::set_clock)
        .advance(|store, by| {
            store.now = store.now + by;
            Ok(())
        })
        .build()
        .expect("one handler each")
}

/// The same todo list, each handler awaiting I/O first, as one over a
/// database would; its sessions made by an async start.
pub fn async_todo_app() -> HandlerDriver<TodoStore> {
    DriverBuilder::new_async(async || {
        ready(()).await;
        Ok(TodoStore::default())
    })
    .command_async::<AddTodo>(async |store, add, _| {
        ready(()).await;
        store.add(add)
    })
    .command_async::<CompleteTodo>(async |store, complete, _| {
        ready(()).await;
        store.complete(&complete.id)
    })
    .query_async::<TodoById>(async |store, id, _| {
        ready(()).await;
        store.by_id(&id)
    })
    .paged_query_async::<Todos>(TAKE, async |store, (), page, _| {
        ready(()).await;
        Exit::Success(store.page(page))
    })
    .clock_async(async |store, at| {
        ready(()).await;
        store.set_clock(at)
    })
    .advance_async(async |store, by: Duration| {
        ready(()).await;
        store.now = store.now + by;
        Ok(())
    })
    .build()
    .expect("one handler each")
}

pub fn add(id: &str, title: &str) -> AddTodo {
    AddTodo {
        id: id.into(),
        title: title.into(),
    }
}

pub fn todo(id: &str, title: &str, done: bool, added: &str) -> Todo {
    Todo {
        id: id.into(),
        title: title.into(),
        done,
        added: super::at(added),
    }
}
