//! The todo list, event-sourced: each todo an aggregate, its commands those
//! of the todo service, and the service's queries answered from the
//! todos' states. The reference the service is verified against, and a
//! second implementation every story of the service holds of.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Ask, Page, PageRequest, Take};
use todo_service::*;

/// One todo, by its id: there once it is added, until it is removed.
pub struct TodoItem;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct TodoState {
    pub there: bool,
    pub title: String,
    pub done: bool,
    pub added: Timestamp,
}

/// A todo not added yet.
impl Default for TodoState {
    fn default() -> TodoState {
        TodoState { there: false, title: String::new(), done: false, added: START }
    }
}

impl TodoState {
    /// The todo, as the service answers it.
    fn todo(&self, id: &str) -> Todo {
        Todo { id: id.to_string(), title: self.title.clone(), done: self.done, added: self.added }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum TodoEvent {
    Added { title: String },
    Completed,
    Removed,
}

impl Aggregate for TodoItem {
    const NAME: &'static str = "TodoItem";
    type State = TodoState;
    type Event = TodoEvent;
    type Commands = (AddTodo, CompleteTodo, RemoveTodo);

    fn evolve(state: TodoState, event: &TodoEvent, envelope: &Envelope<'_>) -> TodoState {
        match event {
            TodoEvent::Added { title } => {
                TodoState { there: true, title: title.clone(), done: false, added: envelope.at() }
            }
            TodoEvent::Completed => TodoState { done: true, ..state },
            TodoEvent::Removed => TodoState::default(),
        }
    }
}

impl Handles<AddTodo> for TodoItem {
    fn target(add: &AddTodo) -> String {
        add.id.clone()
    }

    fn decide(
        state: &TodoState,
        add: &AddTodo,
        _: &Cx<'_>,
    ) -> Result<Vec<TodoEvent>, AddRejection> {
        if add.title.is_empty() {
            return Err(AddRejection::EmptyTitle);
        }
        if state.there {
            return Err(AddRejection::AlreadyAdded);
        }
        Ok(vec![TodoEvent::Added { title: add.title.clone() }])
    }

    fn reply(state: &TodoState, add: &AddTodo) -> Todo {
        state.todo(&add.id)
    }
}

impl Handles<CompleteTodo> for TodoItem {
    fn target(complete: &CompleteTodo) -> String {
        complete.id.clone()
    }

    fn decide(
        state: &TodoState,
        complete: &CompleteTodo,
        _: &Cx<'_>,
    ) -> Result<Vec<TodoEvent>, NoSuchTodo> {
        if !state.there {
            return Err(NoSuchTodo { id: complete.id.clone() });
        }
        Ok(if state.done { Vec::new() } else { vec![TodoEvent::Completed] })
    }

    fn reply(state: &TodoState, complete: &CompleteTodo) -> Todo {
        state.todo(&complete.id)
    }
}

impl Handles<RemoveTodo> for TodoItem {
    fn target(remove: &RemoveTodo) -> String {
        remove.id.clone()
    }

    fn decide(
        state: &TodoState,
        remove: &RemoveTodo,
        _: &Cx<'_>,
    ) -> Result<Vec<TodoEvent>, NoSuchTodo> {
        if !state.there {
            return Err(NoSuchTodo { id: remove.id.clone() });
        }
        Ok(vec![TodoEvent::Removed])
    }

    fn reply(_: &TodoState, _: &RemoveTodo) {}
}

/// Every todo there is, by id.
fn every_todo(ask: &Ask<'_>) -> Vec<Todo> {
    let mut todos: Vec<Todo> = (ask.world().instances::<TodoItem>())
        .filter(|(_, state)| state.there)
        .map(|(todo, state)| state.todo(todo.id()))
        .collect();
    todos.sort_by(|one, other| one.id.cmp(&other.id));
    todos
}

/// Answers the service's queries from the todos' states.
pub struct TodoItems;

impl Answers<TodoById> for TodoItems {
    fn answer(&self, id: &String, ask: &Ask<'_>) -> Exit<Todo, NoSuchTodo> {
        let state = ask.world().state(&TodoItem::at(id));
        if state.there {
            Exit::Success(state.todo(id))
        } else {
            Exit::Failure(NoSuchTodo { id: id.clone() })
        }
    }
}

impl AnswersPages<Todos> for TodoItems {
    fn take(&self) -> Take {
        TAKE
    }

    fn answer_page(&self, (): &(), page: &PageRequest, ask: &Ask<'_>) -> Exit<Page<Todo>, Never> {
        let take = usize::try_from(page.take).unwrap_or(usize::MAX);
        let mut after = (every_todo(ask).into_iter())
            .filter(|todo| page.after.as_ref().is_none_or(|after| todo.id > *after));
        let entries: Vec<Todo> = after.by_ref().take(take).collect();
        let cursor =
            (after.next().is_some()).then(|| entries.last().map(|todo| todo.id.clone())).flatten();
        Exit::Success(Page { entries, cursor })
    }
}

impl Answers<TodoCounts> for TodoItems {
    fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<Counts, Never> {
        let todos = every_todo(ask);
        let done = todos.iter().filter(|todo| todo.done).count();
        Exit::Success(Counts {
            open: i64::try_from(todos.len() - done).unwrap_or(i64::MAX),
            done: i64::try_from(done).unwrap_or(i64::MAX),
        })
    }
}

/// The todo list, event-sourced.
pub fn todo_model() -> Model {
    Model::builder("Todos")
        .aggregate::<TodoItem>()
        .query(TodoById, |_| TodoItems)
        .paged_query(Todos, |_| TodoItems)
        .query(TodoCounts, |_| TodoItems)
        .build()
        .expect("the todo list is well defined")
}
