//! A dynamic story's steps that read what the model holds: `state`,
//! `view`, `emitted`, `streamed`, `query` and `resource`; and a client's
//! `read` and `peek`, judged.

use crate::block::Name;
use crate::dynamic::{EmissionVal, EntryVal, Key, StreamSpec, Val};
use crate::message::{Message, short_type_name};
use crate::model::Services;
use crate::query::Page;
use crate::story::{
    Check, Checking, ClientRead, Dialect, QueryExpect, QueryStep, ReadExpect, ReadStep, Shown,
    Step, StepFailed, StreamId, one_line, summarize_all,
};
use std::rc::Rc;

use super::DynStory;

/// What checks expect, on one line of a report, or `none` when there are none.
fn briefs(dialect: &dyn Dialect, checks: &[Check], none: &str) -> String {
    let expected: Vec<String> = checks.iter().map(|check| check.brief(dialect)).collect();
    one_line(&expected, none)
}

/// What checks expect, as a list on an `expected` line.
fn listed(dialect: &dyn Dialect, checks: &[Check]) -> String {
    let shown: Vec<String> = checks.iter().map(|check| check.show(dialect)).collect();
    dialect.list(&shown)
}

impl DynStory {
    pub(in crate::story) fn state_on(self, stream: StreamId, check: Check) -> Self {
        self.step(Step::State { stream, check })
    }

    pub(in crate::story) fn view_on(self, view: Key, key: &str, check: Option<Check>) -> Self {
        self.step(Step::View { view, key: key.to_string(), check })
    }

    pub(in crate::story) fn emitted_on(self, view: Key, key: &str, expected: Vec<Check>) -> Self {
        let expected = Rc::new(expected);
        let shown = expected.clone();
        self.step(Step::Emitted {
            view,
            key: key.to_string(),
            shown: Some(Rc::new(move |dialect| briefs(dialect, &shown, "nothing"))),
            check: Rc::new(move |dialect, log| {
                if log.len() == expected.len()
                    && expected.iter().zip(log).all(|(check, emitted)| check.passes(&emitted.event))
                {
                    return Ok(());
                }
                let actual: Vec<String> = log.iter().map(|e| dialect.show(&e.event)).collect();
                Err((listed(dialect, &expected), dialect.list(&actual)))
            }),
        })
    }

    pub(in crate::story) fn emitted_is_on(
        self,
        view: Key,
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
                Err(("emissions that pass the check".to_string(), dialect.list(&events)))
            }),
        })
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
                    && expected.iter().zip(actual).all(|(check, entry)| check.passes(&entry.event))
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

    /// A client's read of a key, judged by the validator of what it reads,
    /// and what the step expects of it.
    pub(in crate::story) fn reading(
        self,
        read: ClientRead,
        key: &str,
        expect: ReadExpect,
        carried: Option<Services>,
    ) -> Self {
        self.step(Step::Read(Rc::new(ReadStep { read, key: key.to_string(), expect, carried })))
    }

    pub(in crate::story) fn asking(self, step: QueryStep) -> Self {
        self.step(Step::Query(Rc::new(step)))
    }

    /// The value of type `T` the run's handlers share (the store a
    /// projection writes, taken with [`Resources::shared`](crate::model::Resources::shared))
    /// passes `holds`. Each run has its own: the step reads the one of the
    /// order it runs in.
    pub(crate) fn resource<T: 'static>(self, holds: impl Fn(&T) -> bool + 'static) -> Self {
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

/// What a `query_rows` step expects of a [`Page`] of `Row`s: its rows
/// pass `checks` in order, and no more.
pub(crate) fn rows_of<Row: Message>(checks: Vec<Check>) -> (Shown, QueryExpect) {
    let checks = Rc::new(checks);
    let shown = checks.clone();
    let expect = QueryExpect::Answer(Rc::new(move |dialect, actual, label, fail| {
        let rows: Vec<Val> = (actual.downcast_ref::<Page<Row>>())
            .map(|page| page.entries.iter().cloned().map(Val::new).collect())
            .ok_or_else(|| fail(format!("{label} answered another type")))?;
        if checks.len() == rows.len()
            && checks.iter().zip(&rows).all(|(check, row)| check.passes(row))
        {
            return Ok(());
        }
        let got: Vec<String> = rows.iter().map(|row| dialect.show(row)).collect();
        Err(fail(format!(
            "{label}\n  expected {}\n  actual   {}",
            listed(dialect, &checks),
            dialect.list(&got)
        ))
        .compared(briefs(dialect, &checks, "no rows"), summarize_all(dialect, &rows, "no rows"))
        .labelled(label))
    }));
    (Rc::new(move |dialect: &dyn Dialect| briefs(dialect, &shown, "no rows")), expect)
}

/// What a `query_is` step expects: an answer `check` passes.
pub(crate) fn checked(check: impl Fn(&Val) -> Result<(), String> + 'static) -> QueryExpect {
    QueryExpect::Answer(Rc::new(move |_, actual, _, fail: &dyn Fn(String) -> StepFailed| {
        check(actual).map_err(fail)
    }))
}
