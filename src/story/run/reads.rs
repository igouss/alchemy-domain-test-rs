//! The steps that read what the model holds: `state`, `view`, `emitted`,
//! `query`, `streamed` and `resource`.

use crate::dynamic::{Key, StreamSpec, Val};
use crate::query::PageOptions;
use crate::runtime::{Asking, ask};
use crate::story::step::clip;
use crate::story::{
    Check, CheckEmitted, CheckEntries, CheckResources, Named, QueryAnswer, QueryExpect, StepFailed,
    StreamId,
};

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
        let aggregate = self.known(
            |model| model.aggregate_of(stream.aggregate(), &stream.key),
            fail,
        )?;
        let inner = self.rt.borrow();
        let state = inner
            .stream(&name)
            .map_or(&self.model().aggregates[aggregate].initial, |data| {
                &data.state
            });
        check.verify(self.dialect(), &name.to_string(), state, fail)
    }

    pub(super) fn view(
        &self,
        view: &Named,
        key: &str,
        check: Option<&Check>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        let label = format!("{view}({key})");
        self.known(|model| model.view_of(&view.name, &view.key), fail)?;
        let inner = self.rt.borrow();
        match (
            check,
            inner.views.get(&(view.name.clone(), key.to_string())),
        ) {
            (None, None) => Ok(()),
            (None, Some(state)) => Err(fail(format!(
                "expected {label} to not exist, got {}",
                dialect.show(state)
            ))
            .compared("none", self.brief(state))
            .labelled(label)),
            (Some(check), Some(state)) => check.verify(dialect, &label, state, fail),
            (Some(check), None) => Err(fail(format!("{label} does not exist"))
                .compared(check.expected(dialect), "none")
                .labelled(label)),
        }
    }

    pub(super) fn emitted(
        &self,
        view: &Named,
        key: &str,
        check: &CheckEmitted,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let label = format!("{view}({key})");
        self.known(|model| model.view_of(&view.name, &view.key), fail)?;
        let inner = self.rt.borrow();
        let log = inner
            .emitted
            .get(&(view.name.clone(), key.to_string()))
            .map_or(&[][..], Vec::as_slice);
        if let Err((expected, actual)) = check(self.dialect(), log) {
            return Err(fail(format!(
                "{label}\n  expected {expected}\n  actual   {actual}"
            ))
            .compared(clip(&expected, 80), clip(&actual, 80))
            .labelled(label));
        }
        Ok(())
    }

    /// Ask the run's own query its input.
    pub(super) fn query(
        &mut self,
        query: &str,
        key: &Key,
        input: &Val,
        page: &PageOptions,
        expect: &QueryExpect,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let at = (self.model().query_of(query, key))
            .map_err(|_| fail(format!("{query} is not in the model's `queries`")))?;
        let parent = self.rt.borrow().telemetry.story_span().cloned();
        let asked = ask(
            self.rt,
            Asking {
                query: at,
                input,
                page,
                services: &self.provided,
                parent,
            },
        );
        let answer = asked.map_err(|fault| fail(fault.halting().to_string()))?;
        let dialect = self.dialect();
        let asked = QueryAnswer {
            query,
            input,
            answer,
            expect,
        };
        self.replies.asked(dialect, self.step, asked, &fail)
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
            let inner = self.rt.borrow();
            let log = inner.entries.get(&place).map_or(&[][..], Vec::as_slice);
            let shown = format!("{}/{key}", place.0);
            check(self.dialect(), log, from, &shown).map_err(fail)?
        };
        self.stream_cursors.insert(place, next);
        Ok(())
    }

    pub(super) fn resource(
        &self,
        check: &CheckResources,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        check(&self.rt.borrow().handlers.resources).map_err(fail)
    }
}
