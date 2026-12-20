//! Who reads a view or a stream (upstream's Read.ts). A view or a stream
//! declares the request contexts a client's read of it is sent with and
//! what refuses one (`#[view(context = .., rejection = ..)]`); one that
//! declares either guards its reads, and a model takes it with its
//! validator, which judges each read through a [`Host`](crate::host::Host)
//! from who reads, the key, and the key's state or its latest entry
//! ([`Validates`]). One that judges its own reads
//! (`impl Validates<V> for V`) is registered as it is,
//! `.view(AccountSummary)`; another validator comes with it,
//! [`View::validated_by`] or [`Stream::validated_by`]. One that declares
//! neither lets every read through, as upstream runs no validator for it,
//! and it is registered as it is. A read
//! from inside the model (a policy's, a query's, a rule's, a story step's)
//! is not judged, as upstream judges only a client's read through an Api.
//!
//! # Examples
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::read::{ReadRequest, Validates};
//! # use bank_domain::*;
//! /// Owners and agents read a summary.
//! struct MustOwn;
//!
//! impl Validates<AccountSummary> for MustOwn {
//!     fn validate(
//!         &self,
//!         read: &ReadRequest<'_, CurrentActor>,
//!         summary: Option<&Summary>,
//!     ) -> Result<(), NotOwner> {
//!         must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
//!     }
//! }
//! ```

use crate::View;
use crate::context::{Context, read_without};
use crate::dynamic::{EntryVal, ReadGuard, StreamSpec, Val, Validate, ViewSpec};
use crate::message::typed;
use crate::model::Services;
use crate::resources::Resources;
use crate::stream::{Entry, Stream, entry_of, stream_spec};
use crate::view::view_spec;
use crate::{Defect, Exit};
use std::any::TypeId;
use std::convert::Infallible;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

/// How a client reads a view or a stream (upstream's `Read.Mode`), of the
/// reads this crate serves.
/// See [the module's example](crate::read#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReadMode {
    /// A view key's state, or a stream key's latest entry (upstream's `get`).
    Get,
    /// A stream key's entries (upstream's `list`).
    List,
}

impl ReadMode {
    /// Its name as upstream writes it: `"get"` or `"list"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ReadMode::Get => "get",
            ReadMode::List => "list",
        }
    }
}

impl AsRef<str> for ReadMode {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for ReadMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A client's read, as a validator sees it (upstream's `Read.Request`).
/// See [the module's example](crate::read#examples).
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

/// A model's validator of the reads of `B` (upstream's `V.toLayer(validate)`):
/// a view, judged on its key's state, or a stream's [`Entry`], judged on its
/// key's latest entry. It lets a client's read of a key through, or refuses
/// it. A view or a stream that is its own validator (`impl Validates<V> for
/// V`, `impl Validates<Entry<St>> for St`) is registered as it is, the one
/// value every run shares; another comes with it, `.view(V.validated_by(make))`,
/// each run building it afresh over its [`Resources`].
/// See [the module's example](crate::read#examples).
pub trait Validates<B: sealed::Read>: 'static {
    /// Judge a read from who reads (`read.context()`), how (`read.mode()`),
    /// the key, and what it holds: a view key's state, or a stream key's
    /// latest entry; `None` for a key with none.
    ///
    /// # Errors
    /// The view's or the stream's rejection of the reader.
    fn validate(
        &self,
        read: &ReadRequest<'_, B::Context>,
        held: Option<&B::Held>,
    ) -> Result<(), B::Rejection>;
}

impl<V: View> sealed::Read for V {
    type Context = V::Context;
    type Rejection = V::Rejection;
    type Held = V::State;
}

impl<St: Stream> sealed::Read for Entry<St> {
    type Context = St::Context;
    type Rejection = St::Rejection;
    type Held = Entry<St>;
}

/// A view that declares no request context and no rejection judges its own
/// reads: it lets every read through, as upstream runs no validator for a
/// view nothing guards, and a model registers it as it is.
impl<V: View> Validates<V> for V
where
    V: sealed::Unguarded<(V::Context, V::Rejection)>,
{
    fn validate(
        &self,
        _: &ReadRequest<'_, V::Context>,
        _: Option<&V::State>,
    ) -> Result<(), V::Rejection> {
        Ok(())
    }
}

/// A stream that declares no request context and no rejection, as a view
/// that declares neither, lets every read through.
impl<St: Stream> Validates<Entry<St>> for St
where
    St: sealed::Unguarded<(St::Context, St::Rejection)>,
{
    fn validate(
        &self,
        _: &ReadRequest<'_, St::Context>,
        _: Option<&Entry<St>>,
    ) -> Result<(), St::Rejection> {
        Ok(())
    }
}

/// A view or a stream `B`, with the validator that judges each client's
/// read of it (of a view's state, `Val`, or a stream's latest entry,
/// `EntryVal`): what [`View::validated_by`] and [`Stream::validated_by`]
/// give a model to register.
pub(crate) struct Validated<B, R> {
    guard: ReadGuard<R>,
    block: PhantomData<fn() -> B>,
}

impl<B, R> Validated<B, R> {
    pub(crate) fn new(guard: ReadGuard<R>) -> Self {
        Validated { guard, block: PhantomData }
    }
}

impl<B, R> std::fmt::Debug for Validated<B, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Validated").finish_non_exhaustive()
    }
}

/// How a registration lowers into its spec, which views and streams guard
/// nothing, and why no other crate can implement either (the sealed-trait
/// pattern: the trait is public, the module that holds it is not).
pub(crate) mod sealed {
    use crate::Message;
    use crate::context::Context;
    use crate::dynamic::{StreamSpec, ViewSpec};
    use std::convert::Infallible;

    /// What a validator judges reads of: a view, or a stream's `Entry`.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a view or a stream's `Entry`",
        label = "a validator judges the reads of a view or of a stream's entries",
        note = "a view's validator is a `Validates<AccountSummary>`, a stream's a `Validates<Entry<AccountCard>>`"
    )]
    pub trait Read: 'static {
        /// The request contexts a read of it is sent with.
        type Context: Context;
        /// What its validator refuses a read with.
        type Rejection: Message;
        /// What a read of a key judges: a view key's state, or a stream key's latest entry.
        type Held;
    }

    /// A block whose request contexts and rejection are `G`: one that
    /// guards nothing, `((), Infallible)`.
    pub trait Unguarded<G> {}

    impl<B> Unguarded<((), Infallible)> for B {}

    pub trait LowersView {
        fn lower(self) -> ViewSpec;
    }

    pub trait LowersStream {
        fn lower(self) -> StreamSpec;
    }

    /// What [`ModelBuilder::view`](crate::model::ModelBuilder::view) registers:
    /// a view that judges its own reads (`.view(AccountSummary)`), as every
    /// view that guards nothing does (`.view(LargeMovements)`), or a view with
    /// its validator (`.view(V.validated_by(make))`).
    /// A view that guards its reads (its `Context` or its `Rejection` is not
    /// `()` or `Infallible`) is registered only with a validator.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a view a model registers as it is",
        label = "a view that guards its reads is registered with its validator",
        note = "a view that declares a `context` or a `rejection` judges its own reads (`impl Validates<{Self}> for {Self}`), or comes with its validator: `.view({Self}.validated_by(make))`"
    )]
    pub trait ViewRegistration: LowersView {}

    /// What [`ModelBuilder::stream`](crate::model::ModelBuilder::stream)
    /// registers: a stream that judges its own reads (`.stream(AccountCard)`),
    /// as every stream that guards nothing does, or a stream with its validator,
    /// as `ViewRegistration` is a view's.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a stream a model registers as it is",
        label = "a stream that guards its reads is registered with its validator",
        note = "a stream that declares a `context` or a `rejection` judges its own reads (`impl Validates<Entry<{Self}>> for {Self}`), or comes with its validator: `.stream({Self}.validated_by(make))`"
    )]
    pub trait StreamRegistration: LowersStream {}
}

#[diagnostic::do_not_recommend]
impl<T: sealed::LowersView> sealed::ViewRegistration for T {}

/// A view that judges its own reads, the one value every run shares: one
/// that guards nothing has no validator to run, as upstream runs none for a
/// view nothing guards and no layer validates.
impl<V: View + Validates<V>> sealed::LowersView for V {
    fn lower(self) -> ViewSpec {
        let guard = declared::<V::Context, V::Rejection, Val>();
        if !guard.guarded() {
            return view_spec::<V>();
        }
        let view = Rc::new(self);
        view_spec::<V>().guarded(with_view_validator::<V, V>(guard, move |_| Rc::clone(&view)))
    }
}

impl<V: View> sealed::LowersView for Validated<V, Val> {
    fn lower(self) -> ViewSpec {
        view_spec::<V>().guarded(self.guard)
    }
}

#[diagnostic::do_not_recommend]
impl<T: sealed::LowersStream> sealed::StreamRegistration for T {}

/// A stream that judges its own reads, as a view that does is lowered.
impl<St: Stream + Validates<Entry<St>>> sealed::LowersStream for St {
    fn lower(self) -> StreamSpec {
        let guard = declared::<St::Context, St::Rejection, EntryVal>();
        if !guard.guarded() {
            return stream_spec::<St>();
        }
        let stream = Rc::new(self);
        stream_spec::<St>()
            .guarded(with_stream_validator::<St, St>(guard, move |_| Rc::clone(&stream)))
    }
}

impl<St: Stream> sealed::LowersStream for Validated<St, EntryVal> {
    fn lower(self) -> StreamSpec {
        stream_spec::<St>().guarded(self.guard)
    }
}

pub(crate) fn view_guard<V: View, H: Validates<V>>(
    make: impl Fn(&mut Resources) -> Rc<H> + 'static,
) -> ReadGuard<Val> {
    with_view_validator::<V, H>(declared::<V::Context, V::Rejection, Val>(), make)
}

fn with_view_validator<V: View, H: Validates<V>>(
    guard: ReadGuard<Val>,
    make: impl Fn(&mut Resources) -> Rc<H> + 'static,
) -> ReadGuard<Val> {
    guard.validator(move |resources| {
        let handler = make(resources);
        let validate: Validate<Val> = Rc::new(move |request, state, services| {
            Ok(judged::<V::Context>(V::NAME, request, services, |read| {
                let state = (state.map(|state| typed::<V::State>(state, "a state")).transpose())
                    .map_err(|fault| Defect::new(fault.to_string()))?;
                Ok(handler.validate(read, state).map_err(Val::new))
            }))
        });
        Ok(validate)
    })
}

pub(crate) fn stream_guard<St: Stream, H: Validates<Entry<St>>>(
    make: impl Fn(&mut Resources) -> Rc<H> + 'static,
) -> ReadGuard<EntryVal> {
    with_stream_validator::<St, H>(declared::<St::Context, St::Rejection, EntryVal>(), make)
}

fn with_stream_validator<St: Stream, H: Validates<Entry<St>>>(
    guard: ReadGuard<EntryVal>,
    make: impl Fn(&mut Resources) -> Rc<H> + 'static,
) -> ReadGuard<EntryVal> {
    guard.validator(move |resources| {
        let handler = make(resources);
        let validate: Validate<EntryVal> = Rc::new(move |request, latest, services| {
            Ok(judged::<St::Context>(St::NAME, request, services, |read| {
                let latest = match latest {
                    None => None,
                    Some(entry) => Some(entry_of::<St>(entry).ok_or_else(|| {
                        Defect::new(format!("{}'s latest entry is of another type", St::NAME))
                    })?),
                };
                Ok(handler.validate(read, latest.as_ref()).map_err(Val::new))
            }))
        });
        Ok(validate)
    })
}

fn declared<X: Context, R: 'static, S>() -> ReadGuard<S> {
    let guard = X::declared().into_iter().fold(ReadGuard::new(), ReadGuard::context);
    if TypeId::of::<R>() == TypeId::of::<Infallible>() { guard } else { guard.rejects() }
}

fn judged<X: Context>(
    name: &str,
    request: &ReadRequest<'_>,
    services: &Services,
    judge: impl FnOnce(&ReadRequest<'_, X>) -> Result<Result<(), Val>, Defect>,
) -> Exit<(), Val> {
    let context = match X::read(services) {
        Ok(context) => context,
        Err(missing) => return Exit::Die(read_without(name, &missing)),
    };
    match judge(&ReadRequest { mode: request.mode, key: request.key, context }) {
        Ok(Ok(())) => Exit::Success(()),
        Ok(Err(rejection)) => Exit::Failure(rejection),
        Err(defect) => Exit::Die(defect),
    }
}
