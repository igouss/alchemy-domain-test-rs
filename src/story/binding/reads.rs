use crate::Message;
use crate::block::{Name, StreamRef};
use crate::dynamic::{EmissionVal, Key, StreamSpec, Val};
use crate::message::short_type_name;
use crate::query::PageOptions;
use crate::story::sealed::CheckOutcomeSealed;
use crate::story::{
    Check, DynStory, QueryExpect, QueryStep, StepFailed, StreamId, ViewExpect, Violation,
    rows_extract,
};
use std::rc::Rc;

impl DynStory {
    /// An aggregate instance's state passes `check`.
    pub(crate) fn state(self, stream: &StreamRef, check: Check) -> Self {
        self.state_on(StreamId::named(stream), check)
    }

    /// A view key's state passes `check`.
    pub(crate) fn view(self, view: impl Into<Name>, key: &str, check: Check) -> Self {
        self.view_on(Key::named(view), key, ViewExpect::Exists(check))
    }

    /// No event has reached this view key.
    pub(crate) fn view_none(self, view: impl Into<Name>, key: &str) -> Self {
        self.view_on(Key::named(view), key, ViewExpect::Absent)
    }

    /// Every event a view key has emitted, in order: each passes the check
    /// at its place, and there are no more.
    pub(crate) fn emitted(
        self,
        view: impl Into<Name>,
        key: &str,
        expected: impl IntoIterator<Item = Check>,
    ) -> Self {
        self.emitted_on(Key::named(view), key, expected.into_iter().collect())
    }

    /// Every event a view key has emitted, each with the key's state after
    /// it, passes `holds`.
    pub(crate) fn emitted_is(
        self,
        view: impl Into<Name>,
        key: &str,
        holds: impl Fn(&[EmissionVal]) -> bool + 'static,
    ) -> Self {
        self.emitted_is_on(Key::named(view), key, move |log| holds(log).into_outcome())
    }

    /// The next entries appended to a stream key, since the last `streamed`
    /// step on it: each passes the check at its place. Entries after them
    /// are still new.
    pub(crate) fn streamed(
        self,
        stream: impl Into<Name>,
        key: &str,
        expected: impl IntoIterator<Item = Check>,
    ) -> Self {
        self.streamed_on(StreamSpec::new(stream), key, expected.into_iter().collect())
    }

    /// Nothing new was appended to a stream key since the last `streamed` step on it.
    pub(crate) fn streamed_nothing(self, stream: impl Into<Name>, key: &str) -> Self {
        self.streamed_on(StreamSpec::new(stream), key, Vec::new())
    }

    /// Ask a query (as the services provided so far, who is asking among
    /// them), for a page when it is paged, and its answer passes `check`.
    pub(crate) fn query(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        check: Check,
    ) -> Self {
        self.asking(QueryStep {
            query: Key::named(query),
            input,
            page: Some(page),
            expect: QueryExpect::Answer(check),
            carried: None,
        })
    }

    /// Ask a paged query for a page: its rows pass these checks, in order,
    /// and there are no more. The query answers a [`Page`] of `Row`s (the
    /// host's own value type): each check is given a row as a [`Val`].
    pub(crate) fn query_rows<Row: Message>(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        rows: impl IntoIterator<Item = Check>,
    ) -> Self {
        self.asking(QueryStep {
            query: Key::named(query),
            input,
            page: Some(page),
            expect: QueryExpect::Rows {
                row: short_type_name::<Row>(),
                checks: rows.into_iter().collect(),
                extract: rows_extract::<Row>(),
            },
            carried: None,
        })
    }

    /// Ask a query, and its answer passes `check`: `Err` says why not.
    pub(crate) fn query_is(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        check: impl Fn(&Val) -> Result<(), Violation> + 'static,
    ) -> Self {
        self.asking(QueryStep {
            query: Key::named(query),
            input,
            page: Some(page),
            expect: checked(check),
            carried: None,
        })
    }

    /// Ask a query, and it refuses the caller: assert with what in a
    /// `rejected` step next, or the story fails.
    pub(crate) fn query_rejected(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
    ) -> Self {
        self.asking(QueryStep {
            query: Key::named(query),
            input,
            page: Some(page),
            expect: QueryExpect::Rejection,
            carried: None,
        })
    }
}

fn checked(check: impl Fn(&Val) -> Result<(), Violation> + 'static) -> QueryExpect {
    QueryExpect::Holds(Rc::new(move |_, actual, _, fail: &dyn Fn(String) -> StepFailed| {
        check(actual).map_err(|why| fail(why.to_string()))
    }))
}
