use crate::runtime::RewriteRun;
use crate::story::{Revision, StepFailed, StreamId, Unrevised};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn revise(
        &mut self,
        stream: &StreamId,
        revision: &Revision,
        quietly: bool,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let name = stream.stream.clone();
        self.touch(name.clone());
        self.known(|model| model.aggregate_of(&stream.key), fail)?;
        // The last event a `then` has seen: those after it are still new afterwards.
        let seen = {
            let inner = self.rt.state();
            let from = self.cursors.get(&name).copied().unwrap_or(0);
            inner
                .stream(self.model(), &name)
                .filter(|data| from > 0 && from <= data.events.len())
                .map_or(0, |data| data.events[from - 1].seq)
        };
        let step_id = format!("story:{}", self.step);
        let story_span = self.rt.setup.telemetry.story_span();
        let ran = match revision {
            Revision::Rewrite { key, input, options } => {
                let rewriting = RewriteRun {
                    stream: &name,
                    key,
                    input,
                    rewrite_id: options.rewrite_id.as_deref().unwrap_or(&step_id),
                };
                self.rt
                    .state_mut()
                    .rewrite(self.rt, &rewriting, story_span)
                    .map(drop)
                    .map_err(Unrevised::Rewrite)
            }
            Revision::Compact { key } => self
                .rt
                .state_mut()
                .compact(self.rt, &name, key, story_span)
                .map(drop)
                .map_err(Unrevised::Compact),
        };
        ran.map_err(|unrevised| fail(unrevised.to_string()))?;
        self.settle().await?;
        // Quietly: a `then` after it sees nothing of it.
        let seen = self.rt.state().stream(self.model(), &name).map_or(0, |data| {
            (data.events.iter()).filter(|recorded| quietly || recorded.seq <= seen).count()
        });
        self.cursors.insert(name, seen);
        Ok(())
    }
}
