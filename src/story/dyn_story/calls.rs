//! A dynamic story's steps about calls to external operations: `call`,
//! the answers of a stubbed one, and how a real one ended.

use crate::dynamic::Val;
use crate::message::Exit;
use crate::story::{Check, Ending, Op, Step};

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn call_on(self, op: Op, check: Check) -> Self {
        self.step(Step::Call { op, check })
    }

    pub(in crate::story) fn answer_on(self, op: Op, answer: Exit<Val, Val>) -> Self {
        self.step(Step::Answer { op, answer })
    }

    pub(in crate::story) fn ended_on(self, op: Op, expected: Ending) -> Self {
        self.step(Step::Returned { op, expected })
    }
}
