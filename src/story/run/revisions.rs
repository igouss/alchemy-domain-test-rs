//! The steps that revise recorded events: `rewrite` and `compact`.

use crate::runtime::Inner;
use crate::story::{StepFailed, StreamId};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn revise(
        &mut self,
        stream: &StreamId,
        run: &dyn Fn(&mut Inner, &str) -> Result<(), String>,
        quietly: bool,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let name = stream.stream.clone();
        self.touch(name.clone());
        self.config
            .model
            .0
            .aggregate_of(stream.aggregate(), &stream.key)
            .map_err(|why| fail(why.to_string()))?;
        // The last event a `then` has seen: those after it are still new afterwards.
        let seen = {
            let inner = self.rt.borrow();
            let from = self.cursors.get(&name).copied().unwrap_or(0);
            inner
                .stream(&name)
                .filter(|data| from > 0 && from <= data.events.len())
                .map_or(0, |data| data.events[from - 1].seq)
        };
        let ran = run(&mut self.rt.borrow_mut(), &format!("story:{}", self.step));
        ran.map_err(fail)?;
        self.settle().await?;
        // Quietly: a `then` after it sees nothing of it.
        let seen = self.rt.borrow().stream(&name).map_or(0, |data| {
            (data.events.iter())
                .filter(|recorded| quietly || recorded.seq <= seen)
                .count()
        });
        self.cursors.insert(name, seen);
        Ok(())
    }
}
