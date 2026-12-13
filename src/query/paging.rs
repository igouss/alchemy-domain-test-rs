//! How a query answers each time it is asked: one result, or a page of rows at a time.

use super::{Page, Query};
use crate::message::Message;
use std::marker::PhantomData;

/// A query's [`Paging`](Query::Paging): [`Unpaged`] or [`Paged`], and nothing else.
pub trait Paging: Sealed + 'static {}

/// The [`Paging`] of a query that answers one result.
#[derive(Debug)]
pub enum Unpaged {}

/// The [`Paging`] of a query that answers a [`Page`] of `Row`s at a time (upstream's
/// `paged: true`). Its `Output` is `Page<Row>`.
#[derive(Debug)]
pub struct Paged<Row>(PhantomData<fn() -> Row>);

impl Paging for Unpaged {}
impl<Row: Message> Paging for Paged<Row> {}

/// Keeps [`Paging`] to the two kinds above.
pub trait Sealed {}
impl Sealed for Unpaged {}
impl<Row> Sealed for Paged<Row> {}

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
