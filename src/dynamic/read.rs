//! Who reads a view or a stream (upstream's read contract, Read.ts): the
//! request contexts a client's read is sent with, whether it declares
//! rejections, and the validator that judges each read.

use super::{Fault, Val};
use crate::context::{Context, ContextKey};
use crate::message::Exit;
use crate::model::Services;
use crate::resources::Resources;
use std::fmt;
use std::rc::Rc;

/// How a client reads a view or a stream (upstream's `Read.Mode`), of the
/// reads this crate serves: a view key's state or a stream key's latest
/// entry (`get`), or a stream key's entries (`list`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadMode {
    /// A view key's state, or a stream key's latest entry (upstream's `get`).
    Get,
    /// A stream key's entries (upstream's `list`).
    List,
}

impl fmt::Display for ReadMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ReadMode::Get => "get",
            ReadMode::List => "list",
        })
    }
}

/// A client's read, as a validator sees it (upstream's `Read.Request`): how
/// it reads, the key, and the request contexts the view or the stream
/// declares, as the read was sent with them.
pub struct ReadRequest<'a, X: Context = ()> {
    pub(crate) mode: ReadMode,
    pub(crate) key: &'a str,
    pub(crate) context: X::Ref<'a>,
}

impl<X: Context> fmt::Debug for ReadRequest<'_, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadRequest")
            .field("mode", &self.mode)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl<'a> ReadRequest<'a> {
    /// A read of `key`, as `mode` reads it.
    #[must_use]
    pub fn new(mode: ReadMode, key: &'a str) -> ReadRequest<'a> {
        ReadRequest { mode, key, context: () }
    }
}

impl<'a, X: Context> ReadRequest<'a, X> {
    /// How it reads.
    #[must_use]
    pub fn mode(&self) -> ReadMode {
        self.mode
    }

    /// The key it reads.
    #[must_use]
    pub fn key(&self) -> &'a str {
        self.key
    }

    /// The request contexts it was sent with: `&CurrentActor`, or a tuple of them.
    #[must_use]
    pub fn context(&self) -> X::Ref<'a> {
        self.context
    }
}

/// A validator's judgement of one read, given the read, what it judges (a
/// view key's state, or a stream key's latest entry: `None` before any)
/// and the services the read was sent with: `Exit::Success` lets the read
/// through, `Exit::Failure` refuses it, `Exit::Die` is a defect. A host's
/// callback that fails faults.
pub type Validate<S> =
    Rc<dyn Fn(&ReadRequest<'_>, Option<&S>, &Services) -> Result<Exit<(), Val>, Fault>>;

/// What builds a view's or a stream's validator, once per run, over the run's [`Resources`].
pub type BuildValidator<S> = Rc<dyn Fn(&mut Resources) -> Result<Validate<S>, Fault>>;

/// Who may read a view (`ReadGuard<Val>`, judged on the key's state) or a
/// stream (`ReadGuard<EntryVal>`, judged on the key's latest entry):
/// upstream's `middleware` and `rejects`, and the validator that judges
/// each read (upstream's `toLayer(validate)`). One that declares a context
/// or rejections is guarded, and the model refuses it without its validator.
pub struct ReadGuard<S> {
    pub(crate) context: Vec<ContextKey>,
    pub(crate) rejects: bool,
    pub(crate) validator: Option<BuildValidator<S>>,
}

impl<S> ReadGuard<S> {
    /// One that guards nothing: anyone reads every key.
    #[must_use]
    pub fn new() -> ReadGuard<S> {
        ReadGuard { context: Vec::new(), rejects: false, validator: None }
    }

    /// A request context a read is sent with, which its validator reads.
    #[must_use]
    pub fn context(mut self, context: ContextKey) -> ReadGuard<S> {
        self.context.push(context);
        self
    }

    /// It declares rejections, which its validator refuses a read with.
    #[must_use]
    pub fn rejects(mut self) -> ReadGuard<S> {
        self.rejects = true;
        self
    }

    /// The validator each run builds with `build`.
    #[must_use]
    pub fn validator(
        mut self,
        build: impl Fn(&mut Resources) -> Result<Validate<S>, Fault> + 'static,
    ) -> ReadGuard<S> {
        self.validator = Some(Rc::new(build));
        self
    }

    /// Whether it declares a context or rejections (upstream's `isGuarded`).
    pub(crate) fn guarded(&self) -> bool {
        !self.context.is_empty() || self.rejects
    }
}

impl<S> Default for ReadGuard<S> {
    fn default() -> ReadGuard<S> {
        ReadGuard::new()
    }
}

impl<S> Clone for ReadGuard<S> {
    fn clone(&self) -> ReadGuard<S> {
        ReadGuard {
            context: self.context.clone(),
            rejects: self.rejects,
            validator: self.validator.clone(),
        }
    }
}

impl<S> fmt::Debug for ReadGuard<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadGuard")
            .field("context", &self.context)
            .field("rejects", &self.rejects)
            .field("validated", &self.validator.is_some())
            .finish()
    }
}
