//! A typed spec's query steps: `query`, `query_is`, `query_rejected`, and
//! their paged forms, named and meaning as a story's do.

use crate::driver::QueryRef;
use crate::dynamic::Val;
use crate::message::{Matches, short_type_name};
use crate::query::{Page, PageOptions, PagedQuery, Query};
use crate::story::{Asked, QueryExpect, Shown, answered, holds, matching, rows_of};

use super::Spec;
use super::step::{Expecting, QueryStep};

impl<Q: Query> Spec<Asked<Q>> {
    /// The query refused the caller with exactly this rejection.
    pub fn rejected(self, rejection: Q::Rejection) -> Spec {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }
}

impl<Last> Spec<Last> {
    fn ask<Q: Query, Next>(
        self,
        input: Q::Input,
        page: Option<PageOptions>,
        expecting: Expecting,
        (shown, expect): (Option<Shown>, QueryExpect),
    ) -> Spec<Next> {
        self.then_do(|steps| {
            steps.asking(QueryStep {
                query: QueryRef::of::<Q>(),
                input: Val::new(input),
                page,
                expecting,
                shown,
                expect,
            })
        })
    }

    /// Ask a query (with the services provided so far), and its answer
    /// matches `expected`: a value, or a pattern. A paged query answers its
    /// first page, at its default size.
    pub fn query<Q: Query>(self, input: Q::Input, expected: impl Matches<Q::Output>) -> Spec {
        let check = matching(expected);
        let expect = answered(check.clone());
        self.ask::<Q, ()>(input, None, Expecting::Answer(check), expect)
    }

    /// Ask a query, and its answer passes `check`: `Err` says why not. A
    /// paged query answers its first page, at its default size.
    pub fn query_is<Q: Query>(
        self,
        input: Q::Input,
        check: impl Fn(&Q::Output) -> Result<(), String> + 'static,
    ) -> Spec {
        let expect = (None, holds::<Q::Output>(check));
        self.ask::<Q, ()>(input, None, Expecting::Holds, expect)
    }

    /// Ask a query, and it refuses the caller: assert with what in a
    /// `rejected` step next, or the spec fails.
    pub fn query_rejected<Q: Query>(self, input: Q::Input) -> Spec<Asked<Q>> {
        let expect = (None, QueryExpect::Rejection);
        self.ask::<Q, Asked<Q>>(input, None, Expecting::Rejection, expect)
    }

    /// Like [`query`](Self::query), asking a paged query for one page: the
    /// driver clamps its `take` to the query's page sizes.
    pub fn query_page<Q: PagedQuery>(
        self,
        input: Q::Input,
        page: PageOptions,
        expected: impl Matches<Page<Q::Row>>,
    ) -> Spec {
        let check = matching(expected);
        let expect = answered(check.clone());
        self.ask::<Q, ()>(input, Some(page), Expecting::Answer(check), expect)
    }

    /// Ask a paged query for a page: its rows are these, each a value or a
    /// pattern, in order, and no more.
    pub fn query_rows<Q: PagedQuery>(
        self,
        input: Q::Input,
        page: PageOptions,
        rows: impl IntoIterator<Item = impl Matches<Q::Row>>,
    ) -> Spec {
        let checks: Vec<_> = rows.into_iter().map(matching).collect();
        let (shown, expect) = rows_of(
            |answer: &Val| {
                answer
                    .downcast_ref::<Page<Q::Row>>()
                    .map(|page| page.entries.iter().cloned().map(Val::new).collect())
            },
            checks.clone(),
        );
        let row = short_type_name::<Q::Row>();
        let rows = Expecting::Rows { row, checks };
        self.ask::<Q, ()>(input, Some(page), rows, (Some(shown), expect))
    }

    /// Like [`query_is`](Self::query_is), asking a paged query for one page.
    pub fn query_page_is<Q: PagedQuery>(
        self,
        input: Q::Input,
        page: PageOptions,
        check: impl Fn(&Page<Q::Row>) -> Result<(), String> + 'static,
    ) -> Spec {
        let expect = (None, holds::<Page<Q::Row>>(check));
        self.ask::<Q, ()>(input, Some(page), Expecting::Holds, expect)
    }

    /// Like [`query_rejected`](Self::query_rejected), asking a paged query
    /// for one page.
    pub fn query_page_rejected<Q: PagedQuery>(
        self,
        input: Q::Input,
        page: PageOptions,
    ) -> Spec<Asked<Q>> {
        let expect = (None, QueryExpect::Rejection);
        self.ask::<Q, Asked<Q>>(input, Some(page), Expecting::Rejection, expect)
    }
}
