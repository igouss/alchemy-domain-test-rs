use super::{Fault, Val};
use crate::Exit;
use crate::context::ContextKey;
use crate::model::Services;
use crate::read::ReadRequest;
use crate::resources::Resources;
use std::fmt;
use std::rc::Rc;

/// A validator's judgement of one read, given the read, what it judges (a
/// view key's state, or a stream key's latest entry: `None` before any)
/// and the services the read was sent with: `Exit::Success` lets the read
/// through, `Exit::Failure` refuses it, `Exit::Die` is a defect. A host's
/// callback that fails faults.
pub(crate) type Validate<S> =
    Rc<dyn Fn(&ReadRequest<'_>, Option<&S>, &Services) -> Result<Exit<(), Val>, Fault>>;

/// What builds a view's or a stream's validator, once per run, over the run's [`Resources`].
pub(crate) type BuildValidator<S> = Rc<dyn Fn(&mut Resources) -> Result<Validate<S>, Fault>>;

/// A checked read guard on a built model: a view or a stream that guards its
/// reads always has its validator.
pub(crate) struct ValidatedRead<S> {
    pub(crate) context: Vec<ContextKey>,
    pub(crate) build: BuildValidator<S>,
}

impl<S> Clone for ValidatedRead<S> {
    fn clone(&self) -> ValidatedRead<S> {
        ValidatedRead { context: self.context.clone(), build: self.build.clone() }
    }
}

impl<S> fmt::Debug for ValidatedRead<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ValidatedRead").field("context", &self.context).finish_non_exhaustive()
    }
}

/// Who may read a view (`ReadGuard<Val>`, judged on the key's state) or a
/// stream (`ReadGuard<EntryVal>`, judged on the key's latest entry):
/// upstream's `middleware` and `rejects`, and the validator that judges
/// each read (upstream's `toLayer(validate)`). One that declares a context
/// or rejections is guarded, and the model refuses it without its validator.
pub(crate) enum ReadGuard<S> {
    /// Guards nothing: anyone reads every key.
    Unguarded,
    /// Declares request contexts or rejections, with no validator yet.
    Unvalidated { context: Vec<ContextKey>, rejects: bool },
    /// Guards its reads and has its validator.
    Validated(ValidatedRead<S>),
}

impl<S> ReadGuard<S> {
    /// One that guards nothing: anyone reads every key.
    #[must_use]
    pub(crate) fn new() -> ReadGuard<S> {
        ReadGuard::Unguarded
    }

    /// A request context a read is sent with, which its validator reads.
    #[must_use]
    pub(crate) fn context(self, key: ContextKey) -> ReadGuard<S> {
        match self {
            ReadGuard::Unguarded => ReadGuard::Unvalidated { context: vec![key], rejects: false },
            ReadGuard::Unvalidated { mut context, rejects } => {
                context.push(key);
                ReadGuard::Unvalidated { context, rejects }
            }
            ReadGuard::Validated(mut validated) => {
                validated.context.push(key);
                ReadGuard::Validated(validated)
            }
        }
    }

    /// It declares rejections, which its validator refuses a read with.
    #[must_use]
    pub(crate) fn rejects(self) -> ReadGuard<S> {
        match self {
            ReadGuard::Unguarded => ReadGuard::Unvalidated { context: Vec::new(), rejects: true },
            ReadGuard::Unvalidated { context, .. } => {
                ReadGuard::Unvalidated { context, rejects: true }
            }
            ReadGuard::Validated(validated) => ReadGuard::Validated(validated),
        }
    }

    #[must_use]
    pub(crate) fn validator(
        self,
        build: impl Fn(&mut Resources) -> Result<Validate<S>, Fault> + 'static,
    ) -> ReadGuard<S> {
        let context = match self {
            ReadGuard::Unguarded => Vec::new(),
            ReadGuard::Unvalidated { context, .. }
            | ReadGuard::Validated(ValidatedRead { context, .. }) => context,
        };
        ReadGuard::Validated(ValidatedRead { context, build: Rc::new(build) })
    }

    /// Whether it declares a context or rejections (upstream's `isGuarded`).
    pub(crate) fn guarded(&self) -> bool {
        !matches!(self, ReadGuard::Unguarded)
    }

    /// Check the guard when hosting the view or stream into a model: `Ok(None)`
    /// for unguarded, `Ok(Some(..))` for validated, `Err(())` for guarded without
    /// a validator.
    pub(crate) fn into_validated(self) -> Result<Option<ValidatedRead<S>>, ()> {
        match self {
            ReadGuard::Unguarded => Ok(None),
            ReadGuard::Validated(validated) => Ok(Some(validated)),
            ReadGuard::Unvalidated { .. } => Err(()),
        }
    }
}

impl<S> Default for ReadGuard<S> {
    fn default() -> ReadGuard<S> {
        ReadGuard::new()
    }
}

impl<S> Clone for ReadGuard<S> {
    fn clone(&self) -> ReadGuard<S> {
        match self {
            ReadGuard::Unguarded => ReadGuard::Unguarded,
            ReadGuard::Unvalidated { context, rejects } => {
                ReadGuard::Unvalidated { context: context.clone(), rejects: *rejects }
            }
            ReadGuard::Validated(validated) => ReadGuard::Validated(validated.clone()),
        }
    }
}

impl<S> fmt::Debug for ReadGuard<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadGuard::Unguarded => f.write_str("ReadGuard::Unguarded"),
            ReadGuard::Unvalidated { context, rejects } => f
                .debug_struct("ReadGuard::Unvalidated")
                .field("context", context)
                .field("rejects", rejects)
                .finish(),
            ReadGuard::Validated(validated) => {
                f.debug_tuple("ReadGuard::Validated").field(validated).finish()
            }
        }
    }
}
