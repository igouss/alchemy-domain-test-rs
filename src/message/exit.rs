use crate::Message;
use crate::dynamic::Val;
use std::any::Any;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// What a task, a call or a handler died with: a defect, said in words
/// (upstream's `String(defect)`), and the value it died with, when it died
/// with one (upstream's defect itself). It kills the policy's reaction or the
/// saga run it reaches; a saga run's status keeps it. Two are equal when they
/// say the same. See [`Exit`'s example](crate::Exit#examples).
#[derive(Clone)]
pub struct Defect {
    message: String,
    value: Option<Arc<dyn Any + Send + Sync>>,
}

impl Defect {
    /// A defect, said in words.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Defect {
        Defect { message: message.into(), value: None }
    }

    /// A defect that is `value`, said in words as `message` (upstream's
    /// `String(defect)`): any `Send + Sync` value, read back by its type.
    #[must_use]
    pub fn with_value<T: Any + Send + Sync>(message: impl Into<String>, value: T) -> Defect {
        Defect { message: message.into(), value: Some(Arc::new(value)) }
    }

    /// What it says.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The value it died with, if it died with one of type `T`.
    #[must_use]
    pub fn value<T: 'static>(&self) -> Option<&T> {
        self.value.as_deref()?.downcast_ref()
    }
}

/// As upstream compares `String(defect)`.
impl PartialEq for Defect {
    fn eq(&self, other: &Defect) -> bool {
        self.message == other.message
    }
}

impl Eq for Defect {}

impl Hash for Defect {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.message.hash(state);
    }
}

impl AsRef<str> for Defect {
    fn as_ref(&self) -> &str {
        &self.message
    }
}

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

impl fmt::Debug for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.message, f)
    }
}

/// How a call to an external operation ended: its output, its declared
/// error, or a defect (the transport broke, say), which kills the policy or
/// saga run that made the call.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::{Defect, Exit};
///
/// let paid: Exit<u32, String> = Ok(7).into();
/// assert_eq!(paid.map(|cents| cents * 2), Exit::Success(14));
///
/// let defect = Defect::with_value("socket closed", 104);
/// assert_eq!(defect.value::<i32>(), Some(&104));
/// let broke: Exit<u32, String> = Exit::Die(defect);
/// assert_eq!(broke, Exit::Die(Defect::new("socket closed")));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit<T, E> {
    /// It succeeded with this: an operation's output, a query's answer, a command's reply.
    Success(T),
    /// It ended with the error it declares: an operation's error, a rejection.
    Failure(E),
    /// It died of a defect: a call's death kills the policy or saga run that made it.
    Die(Defect),
}

impl<T, E> Exit<T, E> {
    /// Returns `true` if the ending is [`Exit::Success`].
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Exit::Success(_))
    }

    /// Returns `true` if the ending is [`Exit::Failure`].
    #[must_use]
    pub fn is_failure(&self) -> bool {
        matches!(self, Exit::Failure(_))
    }

    /// Returns `true` if the ending is [`Exit::Die`].
    #[must_use]
    pub fn is_die(&self) -> bool {
        matches!(self, Exit::Die(_))
    }

    /// Borrows the contained success or failure value, cloning any defect.
    #[must_use]
    pub fn as_ref(&self) -> Exit<&T, &E> {
        match self {
            Exit::Success(value) => Exit::Success(value),
            Exit::Failure(error) => Exit::Failure(error),
            Exit::Die(defect) => Exit::Die(defect.clone()),
        }
    }

    /// The same ending, with its output mapped (as `Result::map`).
    #[must_use]
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Exit<U, E> {
        match self {
            Exit::Success(value) => Exit::Success(f(value)),
            Exit::Failure(error) => Exit::Failure(error),
            Exit::Die(defect) => Exit::Die(defect),
        }
    }

    /// The same ending, with its error mapped (as `Result::map_err`).
    #[must_use]
    pub fn map_err<F>(self, f: impl FnOnce(E) -> F) -> Exit<T, F> {
        match self {
            Exit::Success(value) => Exit::Success(value),
            Exit::Failure(error) => Exit::Failure(f(error)),
            Exit::Die(defect) => Exit::Die(defect),
        }
    }
}

impl<T: Message, E: Message> Exit<T, E> {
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
