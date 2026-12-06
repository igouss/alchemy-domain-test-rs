//! A dynamic story's steps that read what the model holds: `state`,
//! `view`, `emitted`, `streamed`, `query` and `resource`.

use crate::dynamic::{EmissionVal, EntryVal, Key, Name, StreamRef, StreamSpec, Val};
use crate::message::{Message, short_type_name};
use crate::query::{Page, PageOptions};
use crate::story::{
    Check, Checking, Dialect, Named, QueryExpect, Shown, Step, StepFailed, StreamId, summarize_all,
};
use std::fmt::Debug;
use std::rc::Rc;

use super::DynScenario;

/// What checks expect, on one line of a report, or `none` when there are none.
fn briefs(dialect: &dyn Dialect, checks: &[Check], none: &str) -> String {
    let expected: Vec<&dyn Debug> = checks.iter().map(Check::shown).collect();
    summarize_all(dialect, &expected, none)
}

/// What checks expect, as a list on an `expected` line.
fn listed(dialect: &dyn Dialect, checks: &[Check]) -> String {
    let shown: Vec<String> = checks
        .iter()
        .map(|check| dialect.show(check.shown()))
        .collect();
    dialect.list(&shown)
}

impl DynScenario {
    /// An aggregate instance's state passes `check`.
    pub fn state(self, stream: &StreamRef, check: Check) -> Self {
        self.state_on(StreamId::named(stream), check)
    }

    pub(in crate::story) fn state_on(self, stream: StreamId, check: Check) -> Self {
        self.step(Step::State { stream, check })
    }

    /// A view key's state passes `check`.
    pub fn view(self, view: impl Into<Name>, key: &str, check: Check) -> Self {
        self.view_on(Named::of_name(view.into()), key, Some(check))
    }

    /// No event has reached this view key.
    pub fn view_none(self, view: impl Into<Name>, key: &str) -> Self {
        self.view_on(Named::of_name(view.into()), key, None)
    }

    pub(in crate::story) fn view_on(self, view: Named, key: &str, check: Option<Check>) -> Self {
        self.step(Step::View {
            view,
            key: key.to_string(),
            check,
        })
    }

    /// Every event a view key has emitted, in order: each passes the check
    /// at its place, and there are no more.
    pub fn emitted(
        self,
        view: impl Into<Name>,
        key: &str,
        expected: impl IntoIterator<Item = Check>,
    ) -> Self {
        self.emitted_on(
            Named::of_name(view.into()),
            key,
            expected.into_iter().collect(),
        )
    }

    pub(in crate::story) fn emitted_on(self, view: Named, key: &str, expected: Vec<Check>) -> Self {
        let expected = Rc::new(expected);
        let shown = expected.clone();
        self.step(Step::Emitted {
            view,
            key: key.to_string(),
            shown: Some(Rc::new(move |dialect| briefs(dialect, &shown, "nothing"))),
            check: Rc::new(move |dialect, log| {
                if log.len() == expected.len()
                    && expected
                        .iter()
                        .zip(log)
                        .all(|(check, emitted)| check.passes(&emitted.event))
                {
                    return Ok(());
                }
                let actual: Vec<String> = log.iter().map(|e| dialect.show(&e.event)).collect();
                Err((listed(dialect, &expected), dialect.list(&actual)))
            }),
        })
    }

    /// Every event a view key has emitted, each with the key's state after
    /// it, passes `holds`.
    pub fn emitted_is(
        self,
        view: impl Into<Name>,
        key: &str,
        holds: impl Fn(&[EmissionVal]) -> bool + 'static,
    ) -> Self {
        self.emitted_is_on(Named::of_name(view.into()), key, holds)
    }

    pub(in crate::story) fn emitted_is_on(
        self,
        view: Named,
        key: &str,
        holds: impl Fn(&[EmissionVal]) -> bool + 'static,
    ) -> Self {
        self.step(Step::Emitted {
            view,
            key: key.to_string(),
            shown: None,
            check: Rc::new(move |dialect, log| {
                if holds(log) {
                    return Ok(());
                }
                let events: Vec<String> = log.iter().map(|e| dialect.show(&e.event)).collect();
                Err((
                    "emissions that pass the check".to_string(),
                    dialect.list(&events),
                ))
            }),
        })
    }

    /// The next entries appended to a stream key, since the last `streamed`
    /// step on it: each passes the check at its place. Entries after them
    /// are still new.
    pub fn streamed(
        self,
        stream: impl Into<Name>,
        key: &str,
        expected: impl IntoIterator<Item = Check>,
    ) -> Self {
        self.streamed_on(StreamSpec::new(stream), key, expected.into_iter().collect())
    }

    /// Nothing new was appended to a stream key since the last `streamed` step on it.
    pub fn streamed_nothing(self, stream: impl Into<Name>, key: &str) -> Self {
        self.streamed_on(StreamSpec::new(stream), key, Vec::new())
    }

    pub(in crate::story) fn streamed_on(
        self,
        stream: StreamSpec,
        key: &str,
        expected: Vec<Check>,
    ) -> Self {
        let expected = Rc::new(expected);
        let shown = expected.clone();
        self.step(Step::Streamed {
            stream,
            key: key.to_string(),
            shown: Rc::new(move |dialect| briefs(dialect, &shown, "nothing new")),
            check: Rc::new(move |dialect, log: &[EntryVal], from, id| {
                let actual = &log[from.min(log.len())..];
                let shown: Vec<String> = actual.iter().map(|e| dialect.show(&e.event)).collect();
                if expected.is_empty() {
                    if actual.is_empty() {
                        return Ok(from);
                    }
                    return Err(format!(
                        "expected nothing new on {id}, got {}",
                        dialect.list(&shown)
                    ));
                }
                if actual.len() >= expected.len()
                    && expected
                        .iter()
                        .zip(actual)
                        .all(|(check, entry)| check.passes(&entry.event))
                {
                    return Ok(from + expected.len());
                }
                Err(format!(
                    "on {id}\n  expected {}\n  actual   {}",
                    listed(dialect, &expected),
                    dialect.list(&shown)
                ))
            }),
        })
    }

    pub(in crate::story) fn ask(
        self,
        query: Name,
        key: Key,
        input: Val,
        page: PageOptions,
        shown: Option<Shown>,
        expect: QueryExpect,
    ) -> Self {
        self.step(Step::Query {
            query,
            key,
            input,
            page,
            shown,
            expect,
        })
    }

    /// Ask a query (as the services provided so far, who is asking among
    /// them), for a page when it is paged, and its answer passes `check`.
    pub fn query(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        check: Check,
    ) -> Self {
        let query = query.into();
        let (shown, expect) = answered(check);
        self.ask(query.clone(), Key::Named(query), input, page, shown, expect)
    }

    /// Ask a paged query for a page: its rows pass these checks, in order,
    /// and there are no more. The query answers a [`Page`] of `Row`s (the
    /// host's own value type): each check is given a row as a [`Val`].
    pub fn query_rows<Row: Message>(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        rows: impl IntoIterator<Item = Check>,
    ) -> Self {
        let query = query.into();
        let (shown, expect) = rows_of(
            |answer: &Val| {
                answer
                    .downcast_ref::<Page<Row>>()
                    .map(|page| page.entries.iter().cloned().map(Val::new).collect())
            },
            rows.into_iter().collect(),
        );
        self.ask(
            query.clone(),
            Key::Named(query),
            input,
            page,
            Some(shown),
            expect,
        )
    }

    /// Ask a query, and its answer passes `check`: `Err` says why not.
    pub fn query_is(
        self,
        query: impl Into<Name>,
        input: Val,
        page: PageOptions,
        check: impl Fn(&Val) -> Result<(), String> + 'static,
    ) -> Self {
        let query = query.into();
        self.ask(
            query.clone(),
            Key::Named(query),
            input,
            page,
            None,
            checked(check),
        )
    }

    /// Ask a query, and it refuses the caller: assert with what in a
    /// `rejected` step next, or the story fails.
    pub fn query_rejected(self, query: impl Into<Name>, input: Val, page: PageOptions) -> Self {
        let query = query.into();
        self.ask(
            query.clone(),
            Key::Named(query),
            input,
            page,
            None,
            QueryExpect::Rejection,
        )
    }

    /// The value of type `T` the run's handlers share (the store a
    /// projection writes, taken with [`Resources::shared`](crate::model::Resources::shared))
    /// passes `holds`. Each run has its own: the step reads the one of the
    /// order it runs in.
    pub fn resource<T: 'static>(self, holds: impl Fn(&T) -> bool + 'static) -> Self {
        let resource = short_type_name::<T>();
        self.step(Step::Resource {
            resource: Name::of_static(resource),
            check: Rc::new(move |resources| match resources.get::<T>() {
                None => Err(format!("no handler of the model shares a {resource}")),
                Some(value) if holds(&value) => Ok(()),
                Some(_) => Err(format!("{resource} does not pass the check")),
            }),
        })
    }
}

/// What a `query` step expects of an answer that passes `check`: the
/// step's line, and the expectation.
pub(crate) fn answered(check: Check) -> (Option<Shown>, QueryExpect) {
    let line = check.clone();
    let shown: Option<Shown> = match &check.0 {
        Checking::Matches { .. } => Some(Rc::new(move |dialect| line.expected(dialect))),
        Checking::Holds(_) => None,
    };
    let expect = QueryExpect::Answer(Rc::new(move |dialect, actual, label, fail| {
        check.verify(dialect, label, actual, fail)
    }));
    (shown, expect)
}

/// What a `query_rows` step expects of a page: its rows (as `rows` reads
/// them from the answer) pass `checks` in order, and no more.
pub(crate) fn rows_of(
    rows: impl Fn(&Val) -> Option<Vec<Val>> + 'static,
    checks: Vec<Check>,
) -> (Shown, QueryExpect) {
    let checks = Rc::new(checks);
    let shown = checks.clone();
    let expect = QueryExpect::Answer(Rc::new(move |dialect, actual, label, fail| {
        let rows = rows(actual).ok_or_else(|| fail(format!("{label} answered another type")))?;
        if checks.len() == rows.len()
            && checks
                .iter()
                .zip(&rows)
                .all(|(check, row)| check.passes(row))
        {
            return Ok(());
        }
        let got: Vec<String> = rows.iter().map(|row| dialect.show(row)).collect();
        let actual: Vec<&dyn Debug> = rows.iter().map(|row| row as &dyn Debug).collect();
        Err(fail(format!(
            "{label}\n  expected {}\n  actual   {}",
            listed(dialect, &checks),
            dialect.list(&got)
        ))
        .compared(
            briefs(dialect, &checks, "no rows"),
            summarize_all(dialect, &actual, "no rows"),
        )
        .labelled(label))
    }));
    (
        Rc::new(move |dialect: &dyn Dialect| briefs(dialect, &shown, "no rows")),
        expect,
    )
}

/// What a `query_is` step expects: an answer `check` passes.
pub(crate) fn checked(check: impl Fn(&Val) -> Result<(), String> + 'static) -> QueryExpect {
    QueryExpect::Answer(Rc::new(
        move |_, actual, _, fail: &dyn Fn(String) -> StepFailed| check(actual).map_err(fail),
    ))
}
