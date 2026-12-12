//! What the steps about calls hold: the call a step is about, and how it
//! expects the call to have ended.

use crate::dynamic::{OperationKey, OperationRef, Val};
use crate::message::Exit;
use crate::runtime::Call;
use crate::saga::{Operation, operation_ref};
use crate::story::{Check, Dialect, Term};

/// How a `returned`, `failed` or `died` step expects a real call to have
/// ended: `Died` is any defect (upstream's `{ _tag: "Died" }`).
#[derive(Clone)]
pub(crate) enum Ending {
    Returned(Val),
    Failed(Val),
    Died,
}

impl Ending {
    /// Whether a call that ended with `actual` ended so.
    pub(in crate::story) fn matches(&self, actual: &Exit<Val, Val>) -> bool {
        match (self, actual) {
            (Ending::Returned(e), Exit::Success(a)) | (Ending::Failed(e), Exit::Failure(a)) => {
                e == a
            }
            (Ending::Died, Exit::Die(_)) => true,
            _ => false,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Op {
    pub(in crate::story) operation: OperationRef,
    pub(in crate::story) tag: Option<String>,
}

impl Op {
    pub(in crate::story) fn of<O: Operation>(tag: Option<&str>) -> Op {
        Op::to(operation_ref::<O>(), tag)
    }
    /// A call to `operation`, named `tag` if a step names it.
    pub(in crate::story) fn to(operation: OperationRef, tag: Option<&str>) -> Op {
        Op { operation, tag: tag.map(str::to_string) }
    }
    pub(in crate::story) fn name(&self) -> String {
        self.operation.full_name()
    }
    pub(in crate::story) fn call_name(&self) -> String {
        match &self.tag {
            Some(tag) => format!("\"{tag}\" {}", self.name()),
            None => self.name(),
        }
    }
    /// Whether it names a typed operation, as a typed story does.
    pub(in crate::story) fn is_typed(&self) -> bool {
        matches!(self.operation.key, OperationKey::Type(_))
    }
    pub(in crate::story) fn is<T>(&self, call: &Call<T>) -> bool {
        call.operation.key == self.operation.key
    }

    /// Check the earliest call to the operation that no step has checked and
    /// whose arguments pass; when there is none, the arguments of every call to it.
    pub(in crate::story) fn check<T>(
        &self,
        dialect: &dyn Dialect,
        calls: &mut [Call<T>],
        check: &Check,
    ) -> Result<(), String> {
        let found = calls
            .iter_mut()
            .find(|call| self.is(call) && !call.expected && check.passes(&call.args));
        if let Some(call) = found {
            call.expected = true;
            call.tag.clone_from(&self.tag);
            return Ok(());
        }
        let made: Vec<String> = calls
            .iter()
            .filter(|call| self.is(call))
            .map(|call| dialect.show(&call.args))
            .collect();
        Err(dialect.list(&made))
    }

    /// The call a step is about: the one its tag names, or the only one to its
    /// operation. `kind` and `verb` word the failure: a `pending` call to
    /// `answer`, an `unasserted` one to `assert`.
    pub(in crate::story) fn find<T>(
        &self,
        dialect: &dyn Dialect,
        calls: &[Call<T>],
        kind: &str,
        verb: &str,
    ) -> Result<usize, String> {
        let name = self.name();
        let at = if let Some(tag) = &self.tag {
            let Some(at) = calls.iter().position(|call| call.tag.as_ref() == Some(tag)) else {
                let tags: Vec<String> = calls
                    .iter()
                    .filter_map(|call| call.tag.as_ref().map(|tag| format!("\"{tag}\"")))
                    .collect();
                return Err(format!(
                    "no {kind} call is named \"{tag}\"; named: {}",
                    super::one_line(&tags, "none")
                ));
            };
            let call = &calls[at];
            if !self.is(call) {
                return Err(format!(
                    "\"{tag}\" names a call to {}, not {name}",
                    call.operation.full_name()
                ));
            }
            at
        } else {
            let mut to_it = calls.iter().enumerate().filter(|(_, call)| self.is(call));
            match (to_it.next(), to_it.count()) {
                (None, _) => return Err(format!("no {kind} call to {name}")),
                (Some((at, _)), 0) => at,
                (Some(_), more) => {
                    return Err(format!(
                        "{} {kind} calls to {name}; name each with {} and {verb} it by tag",
                        more + 1,
                        dialect.term(Term::CallAs)
                    ));
                }
            }
        };
        if calls[at].expected {
            Ok(at)
        } else {
            Err(format!(
                "{} is {verb}ed before a call step checks its arguments",
                calls[at].shown(&|args| dialect.show(args))
            ))
        }
    }
}

/// Whether a `call_as` step already gave a call this name.
pub(in crate::story) fn named<T>(calls: &[Call<T>], tag: &str) -> bool {
    calls.iter().any(|call| call.tag.as_deref() == Some(tag))
}

/// Calls, on one line of a failure.
pub(in crate::story) fn shown<T>(dialect: &dyn Dialect, calls: &[Call<T>]) -> String {
    let shown: Vec<String> =
        calls.iter().map(|call| call.shown(&|args| dialect.show(args))).collect();
    dialect.list(&shown)
}
