use crate::dynamic::Val;
use crate::runtime::{Cause, Inner, Instance, targets};
use crate::story::{
    ExpectedEvents, NotProvided, Outcome, Sending, Sent, StepFailed, StreamId, Term, shown_events,
    summarize_all,
};
use std::collections::HashSet;
use std::collections::hash_map::Entry;

use super::environment::WhenCarried;
use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn given(
        &mut self,
        stream: &StreamId,
        events: &[Val],
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.touch(stream.stream.clone());
        let aggregate = self.known(|model| model.aggregate_of(&stream.key), fail)?;
        let length = {
            let mut inner = self.rt.state_mut();
            let id = stream.stream.key();
            let given = Cause::untraced("given");
            inner
                .commit(self.rt, aggregate, id, events, &given)
                .map_err(|unstorable| fail(unstorable.to_string()))?;
            inner.instance(aggregate, id).map_or(0, |instance| instance.events.len())
        };
        self.cursors.insert(stream.stream.clone(), length);
        self.settle().await
    }

    pub(super) async fn when(
        &mut self,
        command: &Sending,
        command_id: Option<&str>,
        carried: Option<WhenCarried<'_>>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let targets = targets(self.rt, &command.key, &command.command)
            .map_err(|why| fail(why.to_string()))?;
        for stream in &targets {
            self.touch(stream.clone());
        }
        let sent =
            Sent { command: command.key.name(), targets: &targets, payload: &command.command };
        let unprovided = |not_provided: NotProvided| fail(not_provided.to_string());
        let services = self.services.resolve_for(&sent, carried).map_err(unprovided)?;
        let command_id = command_id.map_or_else(|| format!("story:{}", self.step), str::to_string);
        // Upstream's client fails a send under a reused id with
        // `CommandIdReused`, and the story takes it as the command's rejection.
        let outcome = match command.send(self.rt, &command_id, &services) {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(reused)) => Outcome::Rejected(
                (self.dialect().reused(&reused))
                    .map_err(|fault| fail(fault.halting().to_string()))?,
            ),
            Err(why) => return Err(fail(why.to_string())),
        };
        self.replies.sent(self.step, outcome);
        self.settle().await
    }

    pub(super) fn then(
        &mut self,
        stream: &StreamId,
        expected: &ExpectedEvents,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        let name = stream.stream.clone();
        self.touch(name.clone());
        self.known(|model| model.aggregate_of(&stream.key), fail)?;
        let rt = self.rt;
        let inner = rt.state();
        let at = inner.stream_at(self.model(), &name);
        let data = at.map(|at| &inner.streams[at]);
        let length = data.map_or(0, |data| data.events.len());
        let count = expected.count();
        if !expected.is_nothing() && count == 0 {
            return Err(fail(format!(
                "expected events, got only empty {} groups; assert nothing new with {}",
                dialect.term(Term::Groups),
                dialect.term(Term::ThenNothing)
            )));
        }
        let cursor = self.cursors.entry(name.clone());
        let from = match &cursor {
            Entry::Occupied(occupied) => (*occupied.get()).min(length),
            Entry::Vacant(_) => 0,
        };
        if expected.matches_ordered(data, from) && (count > 0 || from == length) {
            *cursor.or_insert(0) = from + count;
            return Ok(());
        }
        let events: Vec<&Val> =
            (from..length).filter_map(|at| Some(&data?.events[at].event)).collect();
        let failed = |message: String| {
            StepFailed::at_step(self.step, message).compared_about(
                name.to_string(),
                shown_events(dialect, expected),
                summarize_all(dialect, events.iter().copied(), "nothing new"),
            )
        };
        let shown: Vec<String> = events.iter().map(|event| dialect.show(event)).collect();
        let got = dialect.list(&shown);
        if count == 0 {
            return Err(failed(format!("Then: expected no new events on {name}, got {got}")));
        }
        let hint = self.reordered(&inner, at, data, expected, from, length.min(from + count));
        Err(failed(format!(
            "Then: on {name}\n  expected {}\n  actual   {got}{hint}",
            expected.show(dialect)
        )))
    }

    /// The right events in an order a `then` rules out: says so when
    /// different commands wrote them in one step, as concurrent reactions
    /// (policies, saga steps) do.
    fn reordered(
        &self,
        inner: &Inner,
        at: Option<usize>,
        data: Option<&Instance>,
        expected: &ExpectedEvents,
        from: usize,
        to: usize,
    ) -> String {
        let writers: HashSet<&str> =
            (from..to).filter_map(|idx| Some(&*data?.events[idx].cause.command_id)).collect();
        let written_in: HashSet<usize> = (from..to)
            .map(|event| {
                let seq = data.map(|data| data.events[event].seq);
                inner
                    .commits
                    .iter()
                    .position(|commit| Some(commit.0) == at && Some(commit.1) == seq)
                    .and_then(|c| self.committed_at.get(c))
                    .copied()
                    .unwrap_or(self.step)
            })
            .collect();
        if expected.matches_unordered(data, from) && writers.len() > 1 && written_in.len() == 1 {
            format!(
                "\n  The same events, in another order. {} different commands wrote them in step {}; if the model does not order them, wrap them in {}",
                writers.len(),
                written_in.iter().next().copied().unwrap_or(self.step),
                self.dialect().term(Term::AnyOrderStep)
            )
        } else {
            String::new()
        }
    }

    pub(super) fn rejected(&mut self, rejection: &Val, fail: impl Fail) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        self.replies.rejected(dialect, rejection, fail)
    }

    pub(super) fn replied(&self, reply: &Val, fail: impl Fail) -> Result<(), StepFailed> {
        self.replies.replied(self.dialect(), reply, fail)
    }
}
