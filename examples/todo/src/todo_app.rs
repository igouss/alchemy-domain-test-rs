use crate::todos::{
    AddTodo, CompleteTodo, CountedTodoTable, RemoveTodo, TodoById, TodoCounts, TodoStore,
    TodoTable, Todos,
};
use alchemy_domain_test::driver::App;
use alchemy_domain_test::{Defect, Timestamp};
use std::future::ready;
use std::time::Duration;

/// The service as one run of a story runs it: its store, and the clock it
/// reads. As an [`App`], it lists the commands it takes and the queries it
/// answers: each has its impl beside it, in [`todos`](crate::todos).
#[derive(Debug)]
pub struct TodoApp {
    /// Where it keeps its todos, of the kind its `Storage` chose.
    pub store: Box<dyn TodoStore>,
    /// What time it is by the service's clock: `START` at first, then as a story sets it.
    pub now: Timestamp,
}

/// When the service's clock starts: 2026-01-01T00:00:00Z, as a model's does.
pub const START: Timestamp = Timestamp::from_millis(1_767_225_600_000);

/// Which store the service keeps its todos in, chosen as it starts, as a
/// deployment's setting would choose it: its [`App::Config`], which
/// `AppDriver::new(Storage::Table)` starts every run's app from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// A [`TodoTable`], which counts what it holds when asked: the service as it ships.
    Table,
    /// A [`CountedTodoTable`], which keeps its counts in columns, and gets them wrong.
    CountedTable,
}

impl Storage {
    /// An empty store of this kind.
    #[must_use]
    pub fn open(self) -> Box<dyn TodoStore> {
        match self {
            Storage::Table => Box::new(TodoTable::default()),
            Storage::CountedTable => Box::new(CountedTodoTable::default()),
        }
    }
}

impl App for TodoApp {
    type Config = Storage;
    type Commands = (AddTodo, CompleteTodo, RemoveTodo);
    type Queries = (TodoById, Todos, TodoCounts);

    fn start(storage: &Storage) -> impl Future<Output = Result<TodoApp, Defect>> {
        ready(Ok(TodoApp { store: storage.open(), now: START }))
    }

    fn set_clock(&mut self, at: Timestamp) -> impl Future<Output = Result<(), Defect>> {
        ready(if at < self.now {
            Err(Defect::new(format!(
                "the clock only moves forward, not from {} to {}",
                self.now, at
            )))
        } else {
            self.now = at;
            Ok(())
        })
    }

    fn advance(&mut self, by: Duration) -> impl Future<Output = Result<(), Defect>> {
        self.now = self.now + by;
        ready(Ok(()))
    }
}
