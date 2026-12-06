//! A dynamic spec's query steps: a query named by its name, asked for a
//! page when it is paged, and what its answer is held against.

use crate::driver::QueryRef;
use crate::dynamic::{Name, Val};
use crate::message::{Message, short_type_name};
use crate::query::{Page, PageOptions};
use crate::story::{Check, QueryExpect, answered, checked, rows_of};
use std::rc::Rc;

use super::dyn_spec::DynSpec;
use super::step::{Expecting, QueryStep, SpecStep};

impl DynSpec {
    pub(crate) fn asking(self, step: QueryStep) -> Self {
        self.step(SpecStep::Query(Rc::new(step)))
    }

    /// Ask a query (with the services provided so far), for a page when it
    /// is paged, and its answer passes `check`.
    pub fn query(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        check: Check,
    ) -> Self {
        let (shown, expect) = answered(check.clone());
        self.asking(QueryStep {
            query: QueryRef::named(query),
            input,
            page: Some(page),
            expecting: Expecting::Answer(check),
            shown,
            expect,
        })
    }

    /// Ask a paged query for a page: its rows pass these checks, in order,
    /// and there are no more. The query answers a [`Page`] of `Row`s:
    /// each check is given a row as a [`Val`].
    pub fn query_rows<Row: Message>(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        rows: impl IntoIterator<Item = Check>,
    ) -> Self {
        let checks: Vec<Check> = rows.into_iter().collect();
        let (shown, expect) = rows_of(
            |answer: &Val| {
                answer
                    .downcast_ref::<Page<Row>>()
                    .map(|page| page.entries.iter().cloned().map(Val::new).collect())
            },
            checks.clone(),
        );
        self.asking(QueryStep {
            query: QueryRef::named(query),
            input,
            page: Some(page),
            expecting: Expecting::Rows {
                row: short_type_name::<Row>(),
                checks,
            },
            shown: Some(shown),
            expect,
        })
    }

    /// Ask a query, and its answer passes `check`: `Err` says why not.
    pub fn query_is(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        check: impl Fn(&Val) -> Result<(), String> + 'static,
    ) -> Self {
        self.asking(QueryStep {
            query: QueryRef::named(query),
            input,
            page: Some(page),
            expecting: Expecting::Holds,
            shown: None,
            expect: checked(check),
        })
    }

    /// Ask a query, and it refuses the caller: assert with what in a
    /// `rejected` step next, or the spec fails.
    pub fn query_rejected(self, query: impl Into<Name>, input: Val, page: PageOptions) -> Self {
        self.asking(QueryStep {
            query: QueryRef::named(query),
            input,
            page: Some(page),
            expecting: Expecting::Rejection,
            shown: None,
            expect: QueryExpect::Rejection,
        })
    }
}
