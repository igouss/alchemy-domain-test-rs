//! Queries: a question a client asks across keys, answered from a store.

use super::{Fault, Val};
use crate::block::Name;
use crate::context::ContextKey;
use crate::message::Exit;
use crate::message::Message;
use crate::query::{Ask, Page, PageRequest};
use crate::resources::Resources;
use std::any::TypeId;
use std::rc::Rc;

/// A query that answers one result, as one run holds it: answer an input.
pub(crate) type QueryHandler = Rc<dyn Fn(&Val, &Ask<'_>) -> Result<Exit<Val, Val>, Fault>>;
/// Answer a paged query's input with the page asked for: what a
/// [`PagedQueryHandler`] calls.
pub(crate) type AnswerPage =
    Rc<dyn Fn(&Val, &PageRequest, &Ask<'_>) -> Result<Exit<PageVal, Val>, Fault>>;

/// A page a paged query answered, as the runtime holds it: a
/// [`Page`](crate::query::Page) of rows, and how many rows it holds (its
/// span's `domain.query.rows`).
#[derive(Clone, Debug)]
pub(crate) struct PageVal {
    page: Val,
    rows: usize,
}

impl PageVal {
    /// `page`, held as a value, with the count of its rows.
    #[must_use]
    pub(crate) fn new<Row: Message>(page: Page<Row>) -> PageVal {
        PageVal { rows: page.entries.len(), page: Val::new(page) }
    }

    /// The page, as a value.
    #[must_use]
    pub(crate) fn page(&self) -> &Val {
        &self.page
    }

    /// How many rows it holds.
    #[must_use]
    pub(crate) fn rows(&self) -> usize {
        self.rows
    }
}
/// Builds a query's handler for one run, over the run's resources.
pub(crate) type BuildQuery = Rc<dyn Fn(&mut Resources) -> Result<QueryHandler, Fault>>;
/// Builds a paged query for one run, over the run's resources.
pub(crate) type BuildPagedQuery = Rc<dyn Fn(&mut Resources) -> Result<PagedQueryHandler, Fault>>;

/// A paged query as one run built it: its page sizes (upstream's `take`,
/// an option of the implementation each run builds) and its handler.
#[derive(Clone)]
pub(crate) struct PagedQueryHandler {
    /// The page sizes a story's page options are clamped to.
    pub sizes: PageSizes,
    /// Answers one input and page request: a page, or the query's rejection.
    pub answer: AnswerPage,
}

impl std::fmt::Debug for PagedQueryHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PagedQueryHandler").field("sizes", &self.sizes).finish_non_exhaustive()
    }
}

/// A paged query's page sizes in one run: rows per page when the caller does
/// not say, and the most a caller may ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PageSizes {
    pub default: u32,
    pub max: u32,
}

impl PageSizes {
    /// Upstream's: 50 rows a page, 500 at most.
    pub(crate) const UPSTREAM: PageSizes = PageSizes { default: 50, max: 500 };
}

/// How each run builds a query: one that answers one result, or a paged one.
#[derive(Clone)]
pub(crate) enum QueryBuild {
    Single(BuildQuery),
    Paged(BuildPagedQuery),
}

/// A query as one run built it.
#[derive(Clone)]
pub(crate) enum BuiltQuery {
    Single(QueryHandler),
    Paged(PagedQueryHandler),
}

/// A read a query waits for (upstream's `waitsFor`): one of the model's
/// projections, views or streams, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    /// One of the model's projections, by name.
    Projection(Name),
    /// One of the model's views, by name.
    View(Name),
    /// One of the model's streams, by name.
    Stream(Name),
}

impl Wait {
    /// The name of what it waits for.
    #[must_use]
    pub(crate) fn name(&self) -> &Name {
        match self {
            Wait::Projection(name) | Wait::View(name) | Wait::Stream(name) => name,
        }
    }
}

/// A query: its name, the reads it waits for, and how each run builds its
/// handler.
#[derive(Clone)]
pub(crate) struct QuerySpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    /// What it waits for, each with the Rust type it was declared by.
    pub(crate) waits: Vec<(Wait, Option<TypeId>)>,
    /// The request contexts it is asked with.
    pub(crate) context: Vec<ContextKey>,
    pub(crate) build: QueryBuild,
}

impl std::fmt::Debug for QuerySpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuerySpec").field("name", &self.name).finish_non_exhaustive()
    }
}

impl QuerySpec {
    /// A query named `name` that answers one result.
    pub(crate) fn single(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<QueryHandler, Fault> + 'static,
    ) -> QuerySpec {
        QuerySpec {
            name: name.into(),
            ty: None,
            waits: Vec::new(),
            context: Vec::new(),
            build: QueryBuild::Single(Rc::new(build)),
        }
    }

    /// A query named `name` that answers pages of rows: each run builds its
    /// handler with its page sizes, and the handler is given the page asked
    /// for, with `take` clamped to them.
    pub(crate) fn paged(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<PagedQueryHandler, Fault> + 'static,
    ) -> QuerySpec {
        QuerySpec {
            name: name.into(),
            ty: None,
            waits: Vec::new(),
            context: Vec::new(),
            build: QueryBuild::Paged(Rc::new(build)),
        }
    }

    /// The request contexts it is asked with (what upstream's query
    /// middleware `provides`): asked without one, it dies before it is
    /// answered. Without it, none.
    #[must_use]
    pub(crate) fn context(mut self, declared: impl IntoIterator<Item = ContextKey>) -> QuerySpec {
        self.context = declared.into_iter().collect();
        self
    }

    /// Build its handler for one run.
    pub(crate) fn build(&self, resources: &mut Resources) -> Result<BuiltQuery, Fault> {
        match &self.build {
            QueryBuild::Single(build) => build(resources).map(BuiltQuery::Single),
            QueryBuild::Paged(build) => build(resources).map(BuiltQuery::Paged),
        }
    }
}
