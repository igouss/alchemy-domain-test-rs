//! The steps that revise recorded events: `rewrite` and `compact`.

use crate::runtime::Run;
use crate::story::{StepFailed, StreamId};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn revise(
        &mut self,
        stream: &StreamId,
        run: &dyn Fn(&Run, &str) -> Result<(), String>,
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
        let ran = run(self.rt, &format!("story:{}", self.step));
        ran.map_err(fail)?;
        self.settle().await?;
        // Quietly: a `then` after it sees nothing of it.
        let seen = self
            .rt
            .state()
            .stream(self.model(), &name)
            .map_or(0, |data| {
                (data.events.iter())
                    .filter(|recorded| quietly || recorded.seq <= seen)
                    .count()
            });
        self.cursors.insert(name, seen);
        Ok(())
    }
}
