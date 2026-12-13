use super::Query;
use crate::Message;
use crate::message::Matches;
use std::fmt;
use std::marker::PhantomData;

/// A query's [`Paging`](Query::Paging): [`Unpaged`] or [`Paged`], and nothing else, as no other
/// crate names it.
pub trait Paging: 'static {}

/// The `Paging` of a query that answers one result.
/// See [the module's example](crate::query#examples).
#[derive(Debug)]
pub enum Unpaged {}

/// The `Paging` of a query that answers a [`Page`] of `Row`s at a time (upstream's
/// `paged: true`). Its `Output` is `Page<Row>`. See [the module's example](crate::query#examples).
#[derive(Debug)]
pub struct Paged<Row>(PhantomData<fn() -> Row>);

impl Paging for Unpaged {}
impl<Row: Message> Paging for Paged<Row> {}

/// A query that answers one result, its [`Paging`](Query::Paging) [`Unpaged`]: an
/// [`Answers`](super::Answers) handler answers it in a model. Every such query is one: there is
/// nothing to implement, and a paged query never is, so it is never registered as answering one
/// result (see [`ModelBuilder::query`](crate::model::ModelBuilder::query)).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is a paged query: register it with `paged_query`, and answer it with `AnswersPages`",
    label = "answers a page of rows at a time"
)]
pub trait UnpagedQuery: Query {}

#[diagnostic::do_not_recommend]
impl<Q: Query> UnpagedQuery for Q where Q: one::AnswersOne<Q::Paging> {}

/// Which [`Paging`] answers one result. A bound on the query itself, not on its `Paging`, so a
/// paged query is refused as [`UnpagedQuery`] says.
pub(crate) mod one {
    use super::Unpaged;

    pub trait AnswersOne<P> {}

    impl<Q> AnswersOne<Unpaged> for Q {}
}

/// A query that answers pages of rows, its [`Paging`](Query::Paging) [`Paged`] and its `Output`
/// a [`Page`] of them, whatever answers it (an [`AnswersPages`](super::AnswersPages) handler in a
/// model, an app's [`Asks`](crate::driver::Asks) impl). Every such query is one: there is nothing
/// to implement.
pub trait PagedQuery: Query<Paging = Paged<Self::Row>, Output = Page<Self::Row>> {
    /// One row of a page.
    type Row: Message;
}

impl<Q, Row> PagedQuery for Q
where
    Q: Query<Paging = Paged<Row>, Output = Page<Row>>,
    Row: Message,
{
    type Row = Row;
}

/// The page a paged query's handler is asked for.
/// See [the module's example](crate::query#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    /// The cursor of the previous page; `None` for the first.
    pub after: Option<String>,
    /// How many rows to answer at most, already clamped.
    pub take: u32,
}

/// A page of a paged query's rows. See [the module's example](crate::query#examples).
#[derive(Clone, Debug, PartialEq)]
pub struct Page<Row> {
    /// The page's rows, in the store's order: at most the `take` asked for.
    pub entries: Vec<Row>,
    /// Pass as `after` for the next page; `None` on the last. The store
    /// chooses its encoding.
    pub cursor: Option<String>,
}

/// How a story asks a paged query: from which cursor, and how many rows.
/// See [the module's example](crate::query#examples).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageOptions {
    pub(crate) after: Option<String>,
    pub(crate) take: Option<i64>,
}

impl PageOptions {
    /// The first page, at the query's default size.
    #[must_use]
    pub fn new() -> Self {
        PageOptions::default()
    }

    /// The page after this cursor.
    #[must_use]
    pub fn after(mut self, cursor: impl Into<String>) -> Self {
        self.after = Some(cursor.into());
        self
    }

    /// This many rows, clamped to the query's limits.
    #[must_use]
    pub fn take(mut self, take: i64) -> Self {
        self.take = Some(take);
        self
    }

    /// The page these options ask a handler with these page sizes for: its
    /// `take` the default when it does not say, else between 1 and the most.
    #[must_use]
    pub fn request(&self, default_take: u32, max_take: u32) -> PageRequest {
        let max = max_take.max(1);
        let take = match self.take {
            None => default_take.clamp(1, max),
            Some(take) => u32::try_from(take.clamp(1, i64::from(max))).unwrap_or(max),
        };
        PageRequest { after: self.after.clone(), take }
    }
}

/// What a `query_rows` step expects of a page: these rows, each a value or a
/// pattern, in order, and no more. Its `Debug` form is the list.
/// See [the module's example](crate::query#examples).
pub struct Rows<M>(pub Vec<M>);

impl<M: fmt::Debug> fmt::Debug for Rows<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(&self.0).finish()
    }
}

impl<Row, M: Matches<Row>> Matches<Page<Row>> for Rows<M> {
    fn matches(&self, actual: &Page<Row>) -> bool {
        self.0.len() == actual.entries.len()
            && self.0.iter().zip(&actual.entries).all(|(m, row)| m.matches(row))
    }
}

impl<Row: Message> Message for Page<Row> {
    fn tag(&self) -> &'static str {
        "Page"
    }
    fn seal(&mut self, seal: &mut crate::vault::Seal) {
        Message::seal(&mut self.entries, seal);
    }
    fn unsealed(&self) -> Option<&str> {
        Message::unsealed(&self.entries)
    }
}
