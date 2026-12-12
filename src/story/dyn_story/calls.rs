//! A dynamic story's steps about calls to external operations: `call`,
//! the answers of a stubbed one, and how a real one ended.

use crate::dynamic::{OperationRef, Val};
use crate::message::{Defect, Exit};
use crate::story::{Ending, Op, Step};
use std::rc::Rc;

use super::DynStory;

/// What a `call` step and its answer steps name: a call to `operation`.
fn op(operation: &OperationRef, tag: Option<&str>) -> Op {
    Op::to(operation.clone(), tag)
}

impl DynStory {
    pub(in crate::story) fn call_on(
        self,
        op: Op,
        matches: Rc<dyn Fn(&Val) -> bool>,
        args: Option<Val>,
    ) -> Self {
        self.step(Step::Call { op, matches, args })
    }

    /// A call to an external operation was made, with arguments that pass
    /// `matches`. Every call needs one: a stubbed call before it is answered,
    /// a real call before it is asserted. Each call is matched once, earliest first.
    pub fn call(self, operation: &OperationRef, matches: impl Fn(&Val) -> bool + 'static) -> Self {
        self.call_on(op(operation, None), Rc::new(matches), None)
    }

    /// Like [`call`](Self::call), naming the call so a later step can answer
    /// or assert exactly it.
    pub fn call_as(
        self,
        tag: &str,
        operation: &OperationRef,
        matches: impl Fn(&Val) -> bool + 'static,
    ) -> Self {
        self.call_on(op(operation, Some(tag)), Rc::new(matches), None)
    }

    pub(in crate::story) fn answer_on(self, op: Op, answer: Exit<Val, Val>) -> Self {
        self.step(Step::Answer { op, answer })
    }

    /// Answer the only waiting call to a stubbed operation with its output.
    pub fn succeed(self, operation: &OperationRef, value: Val) -> Self {
        self.answer_on(op(operation, None), Exit::Success(value))
    }

    /// Answer the call a `call_as` step named with its output.
    pub fn succeed_as(self, tag: &str, operation: &OperationRef, value: Val) -> Self {
        self.answer_on(op(operation, Some(tag)), Exit::Success(value))
    }

    /// Fail a waiting call with the operation's error, as when the vendor refuses.
    pub fn fail(self, operation: &OperationRef, error: Val) -> Self {
        self.answer_on(op(operation, None), Exit::Failure(error))
    }

    /// Fail the call a `call_as` step named with the operation's error.
    pub fn fail_as(self, tag: &str, operation: &OperationRef, error: Val) -> Self {
        self.answer_on(op(operation, Some(tag)), Exit::Failure(error))
    }

    /// Fail a waiting call with a defect, as when the transport breaks: the
    /// policy or saga run that made it dies.
    pub fn die(self, operation: &OperationRef, defect: impl Into<Defect>) -> Self {
        self.answer_on(op(operation, None), Exit::Die(defect.into()))
    }

    /// Fail the call a `call_as` step named with a defect.
    pub fn die_as(self, tag: &str, operation: &OperationRef, defect: impl Into<Defect>) -> Self {
        self.answer_on(op(operation, Some(tag)), Exit::Die(defect.into()))
    }

    pub(in crate::story) fn ended_on(self, op: Op, expected: Ending) -> Self {
        self.step(Step::Returned { op, expected })
    }

    /// A real call to an operation that is not stubbed returned this output.
    pub fn returned(self, operation: &OperationRef, value: Val) -> Self {
        self.ended_on(op(operation, None), Ending::Returned(value))
    }

    /// The real call a `call_as` step named returned this output.
    pub fn returned_as(self, tag: &str, operation: &OperationRef, value: Val) -> Self {
        self.ended_on(op(operation, Some(tag)), Ending::Returned(value))
    }

    /// A real call to an operation that is not stubbed failed with this error.
    pub fn failed(self, operation: &OperationRef, error: Val) -> Self {
        self.ended_on(op(operation, None), Ending::Failed(error))
    }

    /// The real call a `call_as` step named failed with this error.
    pub fn failed_as(self, tag: &str, operation: &OperationRef, error: Val) -> Self {
        self.ended_on(op(operation, Some(tag)), Ending::Failed(error))
    }

    /// A real call to an operation that is not stubbed died, with any defect.
    pub fn died(self, operation: &OperationRef) -> Self {
        self.ended_on(op(operation, None), Ending::Died)
    }

    /// The real call a `call_as` step named died, with any defect.
    pub fn died_as(self, tag: &str, operation: &OperationRef) -> Self {
        self.ended_on(op(operation, Some(tag)), Ending::Died)
    }
}
