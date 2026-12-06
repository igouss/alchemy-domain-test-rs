//! The steps about commands: `given` history, `when`, `then`, `rejected` and `replied`.

use crate::dynamic::{StreamRef, Val};
use crate::runtime::{Inner, Undecided, targets};
use crate::story::{
    ExpectedEvents, Outcome, Sending, Sent, StepFailed, StreamId, Term, shown_events, summarize_all,
};
use std::collections::HashSet;
use std::fmt::Debug;

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn given(
        &mut self,
        stream: &StreamId,
        commit: &dyn Fn(&mut Inner, usize) -> Result<usize, String>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        self.touch(stream.stream.clone());
        let aggregate = self
            .config
            .model
            .0
            .aggregate_of(stream.aggregate(), &stream.key)
            .map_err(|why| fail(why.to_string()))?;
        let length = commit(&mut self.rt.borrow_mut(), aggregate).map_err(fail)?;
        self.cursors.insert(stream.stream.clone(), length);
        self.settle().await
    }

    pub(super) async fn when(
        &mut self,
        command: &Sending,
        command_id: Option<&str>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let targets = targets(
            &self.config.model.0,
            &command.key,
            &command.name,
            &command.command,
        )
        .map_err(|why| fail(why.to_string()))?;
        for stream in &targets {
            self.touch(stream.clone());
        }
        let mut services = self.provided.clone();
        let sent = Sent {
            command: &command.name,
            targets: &targets,
            payload: &command.command,
        };
        for (key, service, make) in &self.computed {
            match make(&sent) {
                Ok(value) => services.insert(key.clone(), value),
                Err(error) => {
                    return Err(fail(format!("{service} could not be provided: {error}")));
                }
            }
        }
        let command_id = command_id.map_or_else(|| format!("story:{}", self.step), str::to_string);
        // Upstream's client fails a send under a reused id with
        // `CommandIdReused`, and the story takes it as the command's rejection.
        let outcome = match command.send(self.rt, &command_id, &services) {
            Ok(outcome) => outcome,
            Err(Undecided::Reused(reused)) => Outcome::Rejected(
                (self.dialect().reused(&reused))
                    .map_err(|fault| fail(format!("a host callback failed: {fault}")))?,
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
        self.config
            .model
            .0
            .aggregate_of(stream.aggregate(), &stream.key)
            .map_err(|why| fail(why.to_string()))?;
        let rt = self.rt;
        let inner = rt.borrow();
        let data = inner.stream(&name);
        let length = data.map_or(0, |data| data.events.len());
        let from = self.cursors.get(&name).copied().unwrap_or(0).min(length);
        let count = expected.count();
        if !expected.is_nothing() && count == 0 {
            return Err(fail(format!(
                "expected events, got only empty {} groups; assert nothing new with {}",
                dialect.term(Term::Groups),
                dialect.term(Term::ThenNothing)
            )));
        }
        if expected.matches(data, from, true) && (count > 0 || from == length) {
            self.cursors.insert(name, from + count);
            return Ok(());
        }
        let events: Vec<&dyn Debug> = (from..length)
            .filter_map(|at| Some(&data?.events[at].event as &dyn Debug))
            .collect();
        let failed = |message: String| {
            StepFailed {
                step: self.step,
                message,
                ..Default::default()
            }
            .compared(
                shown_events(dialect, expected),
                summarize_all(dialect, &events, "nothing new"),
            )
            .labelled(name.to_string())
        };
        let shown: Vec<String> = events.iter().map(|event| dialect.show(*event)).collect();
        let got = dialect.list(&shown);
        if count == 0 {
            return Err(failed(format!(
                "Then: expected no new events on {name}, got {got}"
            )));
        }
        let hint = self.reordered(&inner, &name, expected, from, length.min(from + count));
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
        name: &StreamRef,
        expected: &ExpectedEvents,
        from: usize,
        to: usize,
    ) -> String {
        let data = inner.stream(name);
        let writers: HashSet<&str> = (from..to)
            .filter_map(|at| Some(data?.events[at].cause.command_id.as_str()))
            .collect();
        let at = inner.stream_at(name);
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
        if expected.matches(data, from, false) && writers.len() > 1 && written_in.len() == 1 {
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
        self.replies.rejected(dialect, rejection, &fail)
    }

    pub(super) fn replied(&self, reply: &Val, fail: impl Fail) -> Result<(), StepFailed> {
        self.replies.replied(self.dialect(), reply, &fail)
    }
}
