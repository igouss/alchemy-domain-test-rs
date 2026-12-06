//! A dynamic story's steps that revise recorded events: `rewrite` and
//! `compact`, loud or [`quietly`](DynScenario::quietly).

use crate::dynamic::{Key, Name, StreamRef, Val};
use crate::rewrite::RewriteOptions;
use crate::runtime::RewriteRun;
use crate::story::{Quietly, Revising, Step, StreamId, summarize};
use std::rc::Rc;

use super::DynScenario;

/// A `rewrite` step: its instance, the rewrite (its name and the key the
/// model finds it by), its input and options, and whether the `then`s
/// after it see it.
pub(in crate::story) struct RewriteStep {
    pub stream: StreamId,
    pub rewrite: Name,
    pub key: Key,
    pub input: Val,
    pub options: RewriteOptions,
    pub quietly: bool,
}

impl DynScenario {
    /// Run the model's rewrite `rewrite` on an aggregate instance, with its
    /// input (upstream's `Story.rewrite`): its events and state, then every
    /// view and projection built from it, are rewritten. The story fails when
    /// the rewrite would break one of the aggregate's invariants. A `then`
    /// after it sees only events committed later.
    pub fn rewrite(self, stream: &StreamRef, rewrite: impl Into<Name>, input: Val) -> Self {
        self.rewrite_with(stream, rewrite, input, RewriteOptions::default())
    }

    /// [`rewrite`](Self::rewrite), with its options: the id it runs under
    /// (by default the step's own, `story:<step>`).
    pub fn rewrite_with(
        self,
        stream: &StreamRef,
        rewrite: impl Into<Name>,
        input: Val,
        options: RewriteOptions,
    ) -> Self {
        let rewrite = rewrite.into();
        self.rewrite_on(RewriteStep {
            stream: StreamId::named(stream),
            key: Key::Named(rewrite.clone()),
            rewrite,
            input,
            options,
            quietly: false,
        })
    }

    pub(in crate::story) fn rewrite_on(self, step: RewriteStep) -> Self {
        let RewriteStep {
            stream,
            rewrite,
            key,
            input,
            options,
            quietly,
        } = step;
        let id = stream.stream.key().to_string();
        let aggregate = stream.aggregate().clone();
        let shown = input.clone();
        self.step(Step::Revise {
            kind: Revising::Rewrite,
            stream,
            shown: Rc::new(move |dialect| summarize(dialect, &shown)),
            run: Rc::new(move |inner, step_id| {
                let run = RewriteRun {
                    aggregate: &aggregate,
                    name: &rewrite,
                    key: &key,
                    id: &id,
                    input: &input,
                    rewrite_id: options.rewrite_id.as_deref().unwrap_or(step_id),
                };
                let story_span = inner.telemetry.story_span().cloned();
                inner
                    .rewrite(&run, story_span.as_ref())
                    .map(drop)
                    .map_err(|failure| failure.to_string())
            }),
            quietly,
        })
    }

    /// Compact an aggregate instance now with the model's compaction
    /// `compaction` (upstream's `Story.compact`). The story fails when the
    /// roll-up would lose state. A `then` after it sees the roll-up's events.
    pub fn compact(self, stream: &StreamRef, compaction: impl Into<Name>) -> Self {
        let compaction = compaction.into();
        self.compact_on(
            StreamId::named(stream),
            compaction.clone(),
            Key::Named(compaction),
            false,
        )
    }

    pub(in crate::story) fn compact_on(
        self,
        stream: StreamId,
        compaction: Name,
        key: Key,
        quietly: bool,
    ) -> Self {
        let id = stream.stream.key().to_string();
        let aggregate = stream.aggregate().clone();
        let shown = compaction.clone();
        self.step(Step::Revise {
            kind: Revising::Compact,
            stream,
            shown: Rc::new(move |_| shown.to_string()),
            run: Rc::new(move |inner, _| {
                let story_span = inner.telemetry.story_span().cloned();
                inner
                    .compact(&aggregate, &compaction, &key, &id, story_span.as_ref())
                    .map(drop)
                    .map_err(|failure| failure.to_string())
            }),
            quietly,
        })
    }

    /// The next step, a rewrite or a compaction, done quietly (upstream's
    /// `quietly`): the `then`s after it see nothing of it, neither the
    /// events it changed nor a roll-up, as if it had always been so.
    pub fn quietly(self) -> Quietly<DynScenario> {
        Quietly(self)
    }
}

impl Quietly<DynScenario> {
    /// [`DynScenario::rewrite`], quietly.
    pub fn rewrite(self, stream: &StreamRef, rewrite: impl Into<Name>, input: Val) -> DynScenario {
        self.rewrite_with(stream, rewrite, input, RewriteOptions::default())
    }

    /// [`DynScenario::rewrite_with`], quietly.
    pub fn rewrite_with(
        self,
        stream: &StreamRef,
        rewrite: impl Into<Name>,
        input: Val,
        options: RewriteOptions,
    ) -> DynScenario {
        let rewrite = rewrite.into();
        self.0.rewrite_on(RewriteStep {
            stream: StreamId::named(stream),
            key: Key::Named(rewrite.clone()),
            rewrite,
            input,
            options,
            quietly: true,
        })
    }

    /// [`DynScenario::compact`], quietly.
    pub fn compact(self, stream: &StreamRef, compaction: impl Into<Name>) -> DynScenario {
        let compaction = compaction.into();
        self.0.compact_on(
            StreamId::named(stream),
            compaction.clone(),
            Key::Named(compaction),
            true,
        )
    }
}
