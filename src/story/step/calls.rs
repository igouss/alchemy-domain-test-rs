//! What the steps about calls hold: the call a step is about, and how it
//! expects the call to have ended.

use crate::Exit;
use crate::dynamic::{OperationRef, Val};
use crate::runtime::{Call, CallMatch};
use crate::saga::{Operation, operation_ref};
use crate::story::{Check, Dialect, Term};
use std::fmt;

/// How a `returned`, `failed` or `died` step expects a real call to have
/// ended: `Died` is any defect (upstream's `{ _tag: "Died" }`).
#[derive(Clone)]
pub(crate) enum Ending {
    Returned(Val),
    Failed(Val),
    Died,
}

impl Ending {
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
    pub(in crate::story) fn is<T>(&self, call: &Call<T>) -> bool {
        call.operation.key == self.operation.key
    }

    /// Check the earliest call to the operation `among` the calls that no step has checked and
    /// whose arguments pass; when there is none, the arguments of every call to it.
    pub(in crate::story) fn check<T>(
        &self,
        dialect: &dyn Dialect,
        among: Among,
        calls: &mut [Call<T>],
        check: &Check,
    ) -> Result<(), Unmatched> {
        let found = calls
            .iter_mut()
            .find(|call| self.is(call) && !call.matched.is_matched() && check.passes(&call.args));
        if let Some(call) = found {
            call.matched = CallMatch::Matched { tag: self.tag.clone() };
            return Ok(());
        }
        let made: Vec<String> = calls
            .iter()
            .filter(|call| self.is(call))
            .map(|call| dialect.show(&call.args))
            .collect();
        Err(Unmatched { among, name: self.name(), calls: dialect.list(&made) })
    }

    /// The call a step is about, `among` the calls: the one its tag names, or the only one to
    /// its operation.
    pub(in crate::story) fn find<T>(
        &self,
        dialect: &dyn Dialect,
        among: Among,
        calls: &[Call<T>],
    ) -> Result<usize, NotFound> {
        let name = self.name();
        let at = if let Some(tag) = &self.tag {
            let Some(at) = calls.iter().position(|call| call.matched.tag() == Some(tag.as_str()))
            else {
                let tags: Vec<String> = calls
                    .iter()
                    .filter_map(|call| call.matched.tag().map(|tag| format!("\"{tag}\"")))
                    .collect();
                let named = super::one_line(&tags, "none");
                return Err(NotFound::NoTag { among, tag: tag.clone(), named });
            };
            let call = &calls[at];
            if !self.is(call) {
                let to = call.operation.full_name();
                return Err(NotFound::OtherOperation { tag: tag.clone(), to, name });
            }
            at
        } else {
            let mut to_it = calls.iter().enumerate().filter(|(_, call)| self.is(call));
            match (to_it.next(), to_it.count()) {
                (None, _) => return Err(NotFound::NoCall { among, name }),
                (Some((at, _)), 0) => at,
                (Some(_), more) => {
                    let name_each = dialect.term(Term::CallAs);
                    return Err(NotFound::Several { among, calls: more + 1, name, name_each });
                }
            }
        };
        if calls[at].matched.is_matched() {
            Ok(at)
        } else {
            Err(NotFound::NotChecked { among, call: calls[at].shown(&|args| dialect.show(args)) })
        }
    }
}

/// Which calls a step looks among: those to a stubbed operation that wait for an answer, or
/// those a real one made that no step asserted yet.
#[derive(Clone, Copy)]
pub(in crate::story) enum Among {
    Pending,
    Unasserted,
}

impl Among {
    fn kind(self) -> &'static str {
        match self {
            Among::Pending => "pending",
            Among::Unasserted => "unasserted",
        }
    }

    /// What a step does to a call among them.
    fn verb(self) -> &'static str {
        match self {
            Among::Pending => "answer",
            Among::Unasserted => "assert",
        }
    }
}

/// No call to the operation that no step checked has arguments that pass: the operation, and the
/// arguments of every call to it, listed.
pub(in crate::story) struct Unmatched {
    among: Among,
    name: String,
    calls: String,
}

impl fmt::Display for Unmatched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Unmatched { among, name, calls } = self;
        match among {
            Among::Pending => {
                write!(f, "no unmatched pending call to {name} passes the check; pending: {calls}")
            }
            Among::Unasserted => {
                write!(f, "no unmatched call to {name} passes the check; made: {calls}")
            }
        }
    }
}

/// Why no call is the one a step is about.
pub(in crate::story) enum NotFound {
    /// No call has the step's tag: the tags there are, listed.
    NoTag {
        among: Among,
        tag: String,
        named: String,
    },
    /// The tag names a call to another operation.
    OtherOperation {
        tag: String,
        to: String,
        name: String,
    },
    NoCall {
        among: Among,
        name: String,
    },
    /// Several calls to the operation, and the step names none: how a story names each.
    Several {
        among: Among,
        calls: usize,
        name: String,
        name_each: &'static str,
    },
    /// The call, as it shows, which no call step checked yet.
    NotChecked {
        among: Among,
        call: String,
    },
}

impl fmt::Display for NotFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotFound::NoTag { among, tag, named } => {
                write!(f, "no {} call is named \"{tag}\"; named: {named}", among.kind())
            }
            NotFound::OtherOperation { tag, to, name } => {
                write!(f, "\"{tag}\" names a call to {to}, not {name}")
            }
            NotFound::NoCall { among, name } => write!(f, "no {} call to {name}", among.kind()),
            NotFound::Several { among, calls, name, name_each } => write!(
                f,
                "{calls} {} calls to {name}; name each with {name_each} and {} it by tag",
                among.kind(),
                among.verb()
            ),
            NotFound::NotChecked { among, call } => {
                write!(f, "{call} is {}ed before a call step checks its arguments", among.verb())
            }
        }
    }
}

/// Whether a `call_as` step already gave a call this name.
pub(in crate::story) fn named<'a, T: 'a>(
    calls: impl IntoIterator<Item = &'a Call<T>>,
    tag: &str,
) -> bool {
    calls.into_iter().any(|call| call.matched.tag() == Some(tag))
}

pub(in crate::story) fn shown<'a, T: 'a>(
    dialect: &dyn Dialect,
    calls: impl IntoIterator<Item = &'a Call<T>>,
) -> String {
    let shown: Vec<String> =
        calls.into_iter().map(|call| call.shown(&|args| dialect.show(args))).collect();
    dialect.list(&shown)
}
