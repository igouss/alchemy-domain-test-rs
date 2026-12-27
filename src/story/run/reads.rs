use crate::driver::DriverFuture;
use crate::dynamic::{Key, StreamSpec, Val};
use crate::model::Services;
use crate::query::PageOptions;
use crate::read::ReadMode;
use crate::runtime::{Asking, Judging, ReadOf, ReadTarget, Runtime, ask, judge_read};
use crate::story::report::Compared;
use crate::story::step::{clip, listed};
use crate::story::{
    Check, CheckResources, ClientRead, EmittedExpect, ProbeCheck, QueryAnswer, QueryStep,
    ReadAnswer, ReadStep, Session, StepFailed, StreamId, Unstreamed, ViewExpect, check_holds,
};
use crate::telemetry::SpanContext;
use crate::{Defect, Exit};
use std::collections::hash_map::Entry;
use std::future::ready;

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) fn state(
        &mut self,
        stream: &StreamId,
        check: &Check,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let name = stream.stream.clone();
        self.touch(name.clone());
        let aggregate = self.known(|model| model.aggregate_of(&stream.key), fail)?;
        let inner = self.rt.state();
        let state = inner
            .stream(self.model(), &name)
            .map_or(&self.model().aggregates[aggregate].initial, |data| &data.state);
        check.verify(self.dialect(), &name.to_string(), state, fail)
    }

    pub(super) fn view(
        &self,
        view: &Key,
        key: &str,
        expect: &ViewExpect,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        let label = format!("{view}({key})");
        self.known(|model| model.view_of(view), fail)?;
        let inner = self.rt.state();
        match (expect, inner.views.get(view.name(), key).map(|slot| &slot.state)) {
            (ViewExpect::Absent, None) => Ok(()),
            (ViewExpect::Absent, Some(state)) => {
                Err(fail(format!("expected {label} to not exist, got {}", dialect.show(state)))
                    .compared_about(label, "none", self.brief(state)))
            }
            (ViewExpect::Exists(check), Some(state)) => check.verify(dialect, &label, state, fail),
            (ViewExpect::Exists(check), None) => Err(fail(format!("{label} does not exist"))
                .compared_about(label, check.expected(dialect), "none")),
        }
    }

    pub(super) fn emitted(
        &self,
        view: &Key,
        key: &str,
        expect: &EmittedExpect,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let label = format!("{view}({key})");
        self.known(|model| model.view_of(view), fail)?;
        let inner = self.rt.state();
        let log = inner.views.get(view.name(), key).map_or(&[][..], |slot| slot.emitted.as_slice());
        let dialect = self.dialect();
        let mismatched = match expect {
            EmittedExpect::Events(expected) => {
                if log.len() == expected.len()
                    && expected.iter().zip(log).all(|(check, emitted)| check.passes(&emitted.event))
                {
                    return Ok(());
                }
                let actual: Vec<String> = log.iter().map(|e| dialect.show(&e.event)).collect();
                Compared { expected: listed(dialect, expected), actual: dialect.list(&actual) }
            }
            EmittedExpect::Holds(holds) => {
                match holds(log) {
                    Ok(()) => return Ok(()),
                    Err(Some(why)) => return Err(fail(format!("{label}: {why}"))),
                    Err(None) => {}
                }
                let events: Vec<String> = log.iter().map(|e| dialect.show(&e.event)).collect();
                Compared {
                    expected: "emissions that pass the check".to_string(),
                    actual: dialect.list(&events),
                }
            }
        };
        let Compared { expected, actual } = mismatched;
        Err(fail(format!("{label}\n  expected {expected}\n  actual   {actual}")).compared_about(
            label,
            clip(&expected, 80),
            clip(&actual, 80),
        ))
    }

    pub(super) fn query(&mut self, step: &QueryStep, fail: impl Fail) -> Result<(), StepFailed> {
        let QueryStep { query, input, expect, carried, .. } = step;
        let page = step.page.clone().unwrap_or_default();
        let at = (self.model().query_of(query))
            .map_err(|_| fail(format!("{query} is not in the model's `queries`")))?;
        let parent = self.rt.setup.telemetry.story_span().cloned();
        let services = self.services.static_with(carried.as_ref());
        let asking = Asking { query: at, input, page: &page, services: &services, parent };
        let answer = ask(self.rt, asking).map_err(|fault| fail(fault.halting().to_string()))?;
        let dialect = self.dialect();
        let what = format!("the query {query}");
        let asked = QueryAnswer { what, query: query.name(), input, answer, expect };
        self.replies.asked(dialect, self.step, asked, fail)
    }

    /// Read a view key or a stream key's latest entry as a client does,
    /// with the services provided so far: judged by its validator first.
    pub(super) fn read(&mut self, step: &ReadStep, fail: impl Fail) -> Result<(), StepFailed> {
        let ReadStep { read, key, expect, carried } = step;
        let of = read.of();
        let at = match read {
            ClientRead::View(view) => self.model().view_at(view).map(ReadOf::View),
            ClientRead::Latest(stream) => self.model().stream_of(stream).map(ReadOf::Stream),
        };
        let read_of = at.map_err(|why| fail(why.to_string()))?;
        let parent = self.rt.setup.telemetry.story_span().cloned();
        let services = self.services.static_with(carried.as_ref());
        let judging =
            Judging { read: read_of, mode: ReadMode::Get, key, services: &services, parent };
        let answer = judge_read(self.rt, judging, |target| match target {
            ReadTarget::View(state) => state.cloned(),
            ReadTarget::Stream(log) => {
                log.and_then(|entries| entries.last()).map(|stored| stored.entry.event.clone())
            }
        })
        .map_err(|fault| fail(fault.halting().to_string()))?;
        let what = format!("the read of {of}");
        let answered = ReadAnswer { what, of: of.name(), key, answer, expect };
        self.replies.read(self.dialect(), self.step, answered, fail)
    }

    pub(super) async fn holds(
        &mut self,
        name: &str,
        check: &ProbeCheck,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let parent = self.rt.setup.telemetry.story_span().cloned();
        let services = self.services.static_services();
        let mut session = InRun { rt: self.rt, services: &services, parent };
        check_holds(name, check, &mut session).await.map_err(|not_held| fail(not_held.to_string()))
    }

    pub(super) fn streamed(
        &mut self,
        stream: &StreamSpec,
        key: &str,
        expected: &[Check],
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let model = self.model();
        match model.streams.iter().find(|known| known.name == stream.name) {
            Some(known) if known.ty == stream.ty => {}
            Some(_) => {
                return Err(fail(format!(
                    "{} has a stream of that name of another type {}",
                    stream.name, model.name
                )));
            }
            None => {
                return Err(fail(format!(
                    "{} is not a stream of the model {}",
                    stream.name, model.name
                )));
            }
        }
        let dialect = self.dialect();
        let cursor = self.stream_cursors.entry((stream.name.clone(), key.to_string()));
        let from = match &cursor {
            Entry::Occupied(occupied) => *occupied.get(),
            Entry::Vacant(_) => 0,
        };
        let next = {
            let inner = self.rt.state();
            let log =
                inner.entries.get(&stream.name, key).map_or(&[][..], |log| log.entries.as_slice());
            let actual = &log[from.min(log.len())..];
            let shown: Vec<String> =
                actual.iter().map(|stored| dialect.show(&stored.entry.event)).collect();
            let label = format!("{}/{key}", stream.name);
            if expected.is_empty() {
                if !actual.is_empty() {
                    return Err(fail(
                        Unstreamed::NotNothing { label, got: dialect.list(&shown) }.to_string(),
                    ));
                }
                from
            } else if actual.len() >= expected.len()
                && expected
                    .iter()
                    .zip(actual)
                    .all(|(check, stored)| check.passes(&stored.entry.event))
            {
                from + expected.len()
            } else {
                return Err(fail(
                    Unstreamed::Differs {
                        label,
                        expected: listed(dialect, expected),
                        actual: dialect.list(&shown),
                    }
                    .to_string(),
                ));
            }
        };
        *cursor.or_insert(0) = next;
        Ok(())
    }

    pub(super) fn resource(
        &self,
        check: &CheckResources,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        check(&self.rt.setup.handlers.resources.borrow())
            .map_err(|unshared| fail(unshared.to_string()))
    }
}

/// The model's queries, asked in a story's run as its `query` steps ask
/// them: what a `holds` step's check reads it through.
struct InRun<'r> {
    rt: &'r Runtime,
    services: &'r Services,
    parent: Option<SpanContext>,
}

impl Session for InRun<'_> {
    /// A query not in the model dies; one whose host callback faults dies
    /// too, and the fault halts the run.
    fn ask<'b>(
        &'b mut self,
        query: &'b Key,
        input: &'b Val,
        page: &'b PageOptions,
        carried: &'b Services,
    ) -> DriverFuture<'b, Exit<Val, Val>> {
        let asked = match self.rt.setup.model.query_of(query) {
            Err(why) => Exit::Die(Defect::new(why.to_string())),
            Ok(at) => {
                let parent = self.parent.clone();
                let services = &self.services.clone().overlaid(carried);
                let asking = Asking { query: at, input, page, services, parent };
                ask(self.rt, asking).unwrap_or_else(|fault| {
                    let defect = fault.defect();
                    self.rt.fault(fault);
                    Exit::Die(defect)
                })
            }
        };
        Box::pin(ready(asked))
    }
}
