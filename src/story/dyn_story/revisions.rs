//! A dynamic story's steps that revise recorded events: `rewrite` and
//! `compact`.

use crate::dynamic::{Key, Val};
use crate::rewrite::RewriteOptions;
use crate::runtime::{RewriteRun, Run};
use crate::story::{Revising, Step, StreamId, summarize};
use std::rc::Rc;

use super::DynStory;

/// A `rewrite` step: its instance, the rewrite, its input and options, and
/// whether the `then`s after it see it.
pub(in crate::story) struct RewriteStep {
    pub stream: StreamId,
    pub key: Key,
    pub input: Val,
    pub options: RewriteOptions,
    pub quietly: bool,
}

impl DynStory {
    pub(in crate::story) fn rewrite_on(self, step: RewriteStep) -> Self {
        let RewriteStep { stream, key, input, options, quietly } = step;
        let id = stream.stream.key().to_string();
        let aggregate = stream.aggregate().clone();
        let shown = input.clone();
        self.step(Step::Revise {
            kind: Revising::Rewrite,
            stream,
            shown: Rc::new(move |dialect| summarize(dialect, &shown)),
            run: Rc::new(move |run: &Run, step_id| {
                let rewriting = RewriteRun {
                    aggregate: &aggregate,
                    key: &key,
                    id: &id,
                    input: &input,
                    rewrite_id: options.rewrite_id.as_deref().unwrap_or(step_id),
                };
                let story_span = run.setup.telemetry.story_span();
                (run.state_mut())
                    .rewrite(&run.setup, &rewriting, story_span)
                    .map(drop)
                    .map_err(|failure| failure.to_string())
            }),
            quietly,
        })
    }

    pub(in crate::story) fn compact_on(self, stream: StreamId, key: Key, quietly: bool) -> Self {
        let id = stream.stream.key().to_string();
        let aggregate = stream.aggregate().clone();
        let shown = key.to_string();
        self.step(Step::Revise {
            kind: Revising::Compact,
            stream,
            shown: Rc::new(move |_| shown.clone()),
            run: Rc::new(move |run: &Run, _| {
                let story_span = run.setup.telemetry.story_span();
                (run.state_mut())
                    .compact(&run.setup, &aggregate, &key, &id, story_span)
                    .map(drop)
                    .map_err(|failure| failure.to_string())
            }),
            quietly,
        })
    }
}
