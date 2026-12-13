//! The steps that read what the model holds, and a client's reads, judged.

use crate::driver::DriverFuture;
use crate::dynamic::{Key, StreamSpec, Val};
use crate::model::Services;
use crate::query::PageOptions;
use crate::read::ReadMode;
use crate::runtime::{Asking, Judging, ReadOf, Runtime, ask, judge};
use crate::story::report::Compared;
use crate::story::step::{clip, with_carried};
use crate::story::{
    Check, CheckEmitted, CheckEntries, CheckResources, ClientRead, ProbeCheck, QueryAnswer,
    QueryStep, ReadAnswer, ReadStep, Session, StepFailed, StreamId, check_holds,
};
use crate::telemetry::SpanContext;
use crate::{Defect, Exit};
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
        check: Option<&Check>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        let label = format!("{view}({key})");
        self.known(|model| model.view_of(view), fail)?;
        let inner = self.rt.state();
        match (check, inner.views.get(&(view.name.clone(), key.to_string()))) {
            (None, None) => Ok(()),
            (None, Some(state)) => {
                Err(fail(format!("expected {label} to not exist, got {}", dialect.show(state)))
                    .compared("none", self.brief(state))
                    .labelled(label))
            }
            (Some(check), Some(state)) => check.verify(dialect, &label, state, fail),
            (Some(check), None) => Err(fail(format!("{label} does not exist"))
                .compared(check.expected(dialect), "none")
                .labelled(label)),
        }
    }

    pub(super) fn emitted(
        &self,
        view: &Key,
        key: &str,
        check: &CheckEmitted,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let label = format!("{view}({key})");
        self.known(|model| model.view_of(view), fail)?;
        let inner = self.rt.state();
        let log =
            inner.emitted.get(&(view.name.clone(), key.to_string())).map_or(&[][..], Vec::as_slice);
        if let Err(Compared { expected, actual }) = check(self.dialect(), log) {
            return Err(fail(format!("{label}\n  expected {expected}\n  actual   {actual}"))
                .compared(clip(&expected, 80), clip(&actual, 80))
                .labelled(label));
        }
        Ok(())
    }

    pub(super) fn query(&mut self, step: &QueryStep, fail: impl Fail) -> Result<(), StepFailed> {
        let QueryStep { query, input, expect, carried, .. } = step;
        let page = step.page.clone().unwrap_or_default();
        let at = (self.model().query_of(query))
            .map_err(|_| fail(format!("{query} is not in the model's `queries`")))?;
        let parent = self.rt.setup.telemetry.story_span().cloned();
        let services = &with_carried(&self.provided, carried.as_ref());
        let asking = Asking { query: at, input, page: &page, services, parent };
        let answer = ask(self.rt, asking).map_err(|fault| fail(fault.halting().to_string()))?;
        let dialect = self.dialect();
        let what = format!("the query {query}");
        let asked = QueryAnswer { what, query: &query.name, input, answer, expect };
        self.replies.asked(dialect, self.step, asked, &fail)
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
        let services = &with_carried(&self.provided, carried.as_ref());
        let judging = Judging { read: read_of, mode: ReadMode::Get, key, services, parent };
        let judged = judge(self.rt, judging).map_err(|fault| fail(fault.halting().to_string()))?;
        let answer = match judged {
            Exit::Success(()) => {
                let place = (of.name.clone(), key.clone());
                let inner = self.rt.state();
                Exit::Success(match read {
                    ClientRead::View(_) => inner.views.get(&place).cloned(),
                    ClientRead::Latest(_) => inner
                        .entries
                        .get(&place)
                        .and_then(|log| log.last())
                        .map(|entry| entry.event.clone()),
                })
            }
            Exit::Failure(rejection) => Exit::Failure(rejection),
            Exit::Die(defect) => Exit::Die(defect),
        };
        let what = format!("the read of {of}");
        let answered = ReadAnswer { what, of: &of.name, key, answer, expect };
        self.replies.read(self.dialect(), self.step, answered, &fail)
    }

    pub(super) async fn holds(
        &mut self,
        name: &str,
        check: &ProbeCheck,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let parent = self.rt.setup.telemetry.story_span().cloned();
        let mut session = InRun { rt: self.rt, services: &self.provided, parent };
        check_holds(name, check, &mut session).await.map_err(|not_held| fail(not_held.to_string()))
    }

    pub(super) fn streamed(
        &mut self,
        stream: StreamSpec,
        key: &str,
        check: &CheckEntries,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let model = self.model();
        if !model.streams.contains(&stream) {
            let why = if model.streams.iter().any(|known| known.name == stream.name) {
                "has a stream of that name of another type"
            } else {
                "is not a stream of the model"
            };
            return Err(fail(format!("{} {why} {}", stream.name, model.name)));
        }
        let place = (stream.name, key.to_string());
        let from = self.stream_cursors.get(&place).copied().unwrap_or(0);
        let next = {
            let inner = self.rt.state();
            let log = inner.entries.get(&place).map_or(&[][..], Vec::as_slice);
            let shown = format!("{}/{key}", place.0);
            check(self.dialect(), log, from, &shown)
                .map_err(|unstreamed| fail(unstreamed.to_string()))?
        };
        self.stream_cursors.insert(place, next);
        Ok(())
    }

    pub(super) fn resource(
        &self,
        check: &CheckResources,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        check(&self.rt.setup.handlers.resources).map_err(|unshared| fail(unshared.to_string()))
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
                    self.rt.state_mut().fault(fault);
                    Exit::Die(defect)
                })
            }
        };
        Box::pin(ready(asked))
    }
}
