//! How a handler or a call ends: an [`Exit`], whose `Die` holds a [`Defect`].

use crate::Message;
use crate::dynamic::Val;
use std::fmt;

/// What a task, a call or a handler died with: a defect, said in words
/// (upstream's `String(defect)`), and the value it died with, when it died
/// with one (upstream's defect itself). It kills the policy's reaction or the
/// saga run it reaches; a saga run's status keeps it.
#[derive(Clone)]
pub struct Defect {
    message: String,
    value: Option<Val>,
}

impl Defect {
    /// A defect, said in words.
    pub fn new(message: impl Into<String>) -> Defect {
        Defect { message: message.into(), value: None }
    }

    /// A defect that is `value`, said in words as `message` (upstream's
    /// `String(defect)`).
    pub fn with_value<T: Message>(message: impl Into<String>, value: T) -> Defect {
        Defect::with_val(message, Val::new(value))
    }

    /// A defect that is `value`, as a model defined at run time holds it.
    pub(crate) fn with_val(message: impl Into<String>, value: Val) -> Defect {
        Defect { message: message.into(), value: Some(value) }
    }

    /// What it says.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The value it died with, if it died with one of type `T`.
    #[must_use]
    pub fn value<T: 'static>(&self) -> Option<&T> {
        self.value.as_ref()?.downcast_ref()
    }
}

/// Two defects are equal when they say the same, as upstream compares
/// `String(defect)`.
impl PartialEq for Defect {
    fn eq(&self, other: &Defect) -> bool {
        self.message == other.message
    }
}

impl Eq for Defect {}

impl From<String> for Defect {
    fn from(message: String) -> Defect {
        Defect::new(message)
    }
}

impl From<&str> for Defect {
    fn from(message: &str) -> Defect {
        Defect::new(message)
    }
}

impl fmt::Display for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Defect {}

/// As its words are written in Rust: `"socket closed"`.
impl fmt::Debug for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.message, f)
    }
}

/// How a call to an external operation ended: its output, its declared
/// error, or a defect (the transport broke, say), which kills the policy or
/// saga run that made the call. An adapter that never dies returns a
/// `Result`, which converts.
#[derive(Clone, Debug, PartialEq)]
pub enum Exit<T, E> {
    /// It succeeded with this: an operation's output, a query's answer, a command's reply.
    Success(T),
    /// It ended with the error it declares: an operation's error, a rejection.
    Failure(E),
    /// It died of a defect: a call's death kills the policy or saga run that made it.
    Die(Defect),
}

impl<T, E> Exit<T, E> {
    /// The same ending, with its output mapped (as `Result::map`).
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Exit<U, E> {
        match self {
            Exit::Success(value) => Exit::Success(f(value)),
            Exit::Failure(error) => Exit::Failure(error),
            Exit::Die(defect) => Exit::Die(defect),
        }
    }

    /// The same ending, with its error mapped (as `Result::map_err`).
    pub fn map_err<F>(self, f: impl FnOnce(E) -> F) -> Exit<T, F> {
        match self {
            Exit::Success(value) => Exit::Success(value),
            Exit::Failure(error) => Exit::Failure(f(error)),
            Exit::Die(defect) => Exit::Die(defect),
        }
    }
}

impl<T: Message, E: Message> Exit<T, E> {
    /// The same ending, its output and error as the runtime holds them.
    pub(crate) fn erased(self) -> Exit<Val, Val> {
        self.map(Val::new).map_err(Val::new)
    }
}

impl<T, E> From<Result<T, E>> for Exit<T, E> {
    fn from(result: Result<T, E>) -> Self {
        match result {
            Ok(value) => Exit::Success(value),
            Err(error) => Exit::Failure(error),
        }
    }
}
