use crate::Exit;
use crate::dynamic::Val;
use crate::story::{Check, Ending, ModelStep, Op, Step};

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn call_on(self, op: Op, check: Check) -> Self {
        self.step(Step::Model(ModelStep::Call { op, check }))
    }

    pub(in crate::story) fn answer_on(self, op: Op, answer: Exit<Val, Val>) -> Self {
        self.step(Step::Model(ModelStep::Answer { op, answer }))
    }

    pub(in crate::story) fn ended_on(self, op: Op, expected: Ending) -> Self {
        self.step(Step::Model(ModelStep::Returned { op, expected }))
    }
}
