//! Who reads a view or a stream (upstream's Read.ts). A view or a stream
//! declares the request contexts a client's read of it is sent with and
//! what refuses one (`#[view(context = .., rejection = ..)]`); one that
//! declares either guards its reads, and a model takes it with its
//! validator, which judges each read through a [`Host`](crate::host::Host)
//! from who reads, the key, and the key's state ([`ValidatesView`]) or its
//! latest entry ([`ValidatesStream`]). One that judges its own reads
//! (`impl ValidatesView<V> for V`) is registered as it is,
//! `.view(AccountSummary)`; another validator comes with it,
//! [`View::validated_by`] or [`Stream::validated_by`]. One that declares
//! neither is an [`UnguardedView`] or an [`UnguardedStream`]: anyone reads
//! it, and it is registered as it is. A read
//! from inside the model (a policy's, a query's, a rule's, a story step's)
//! is not judged, as upstream judges only a client's read through an Api.
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::read::{ReadRequest, ValidatesView};
//! # use bank_domain::*;
//! /// Owners and agents read a summary.
//! struct MustOwn;
//!
//! impl ValidatesView<AccountSummary> for MustOwn {
//!     fn validate(
//!         &self,
//!         read: &ReadRequest<'_, CurrentActor>,
//!         summary: Option<&Summary>,
//!     ) -> Result<(), NotOwner> {
//!         must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
//!     }
//! }
//! ```

use crate::context::{Context, read_without};
use crate::dynamic::{EntryVal, ReadGuard, StreamSpec, Val, Validate, ViewSpec};
use crate::message::{Defect, Exit, Never, typed};
use crate::model::Services;
use crate::resources::Resources;
use crate::stream::{Entry, Stream, entries_of, stream_spec};
use crate::view::{View, view_spec};
use std::any::TypeId;
use std::fmt;
use std::marker::PhantomData;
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

/// A model's validator of the view `V`'s reads (upstream's
/// `V.toLayer(validate)`): it lets a client's read of a key through, or
/// refuses it. A view that is its own validator (`impl ValidatesView<V> for
/// V`) is registered as it is, `.view(V)`, the one value every run shares;
/// another comes with it, `.view(V.validated_by(make))`, each run building
/// it afresh over its [`Resources`].
pub trait ValidatesView<V: View>: 'static {
    /// Judge a read from who reads (`read.context()`), how (`read.mode()`),
    /// the key, and its state: `None` for a key no event reached.
    ///
    /// # Errors
    /// The view's rejection of the reader.
    fn validate(
        &self,
        read: &ReadRequest<'_, V::Context>,
        state: Option<&V::State>,
    ) -> Result<(), V::Rejection>;
}

/// A model's validator of the stream `St`'s reads, as [`ValidatesView`] is
/// a view's, judged on the key's latest entry.
pub trait ValidatesStream<St: Stream>: 'static {
    /// Judge a read from who reads, how, the key, and its latest entry:
    /// `None` for a key with none.
    ///
    /// # Errors
    /// The stream's rejection of the reader.
    fn validate(
        &self,
        read: &ReadRequest<'_, St::Context>,
        latest: Option<&Entry<St>>,
    ) -> Result<(), St::Rejection>;
}

/// A view anyone reads: it declares no request context and no rejection,
/// so it lets every read through, and a model registers it as it is,
/// `.view(LargeMovements)`. [`#[derive(View)]`](macro@crate::view::View)
/// implements it for a view whose `#[view(..)]` says neither `context` nor
/// `rejection`; a view implemented by hand that guards nothing says so. A
/// view that declares either cannot.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::read::UnguardedView;
/// # use bank_domain::Account;
/// /// How many events each account recorded.
/// #[derive(Debug)]
/// struct Movements;
///
/// impl Block for Movements {
///     const NAME: &'static str = "Movements";
/// }
///
/// impl View for Movements {
///     type State = u32;
///     type Event = Never;
///     type Context = ();
///     type Rejection = Never;
///
///     fn sources(sources: &mut ViewSources<Self>) {
///         sources.from::<Account>();
///     }
/// }
///
/// impl Folds<Account> for Movements {
///     fn fold(moved: u32, _: &Fold<'_, Account>) -> u32 {
///         moved + 1
///     }
/// }
///
/// impl UnguardedView for Movements {}
///
/// Model::builder("Bank").aggregate(Account).view(Movements).build().unwrap();
/// ```
pub trait UnguardedView: View<Context = (), Rejection = Never> {}

impl<V: UnguardedView> ValidatesView<V> for V {
    fn validate(&self, _: &ReadRequest<'_>, _: Option<&V::State>) -> Result<(), Never> {
        Ok(())
    }
}

/// A stream anyone reads, as [`UnguardedView`] is a view:
/// [`#[derive(Stream)]`](macro@crate::stream::Stream) implements it for a
/// stream whose `#[stream(..)]` says neither `context` nor `rejection`,
/// and a stream implemented by hand that guards nothing says so.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::read::UnguardedStream;
/// # use bank_domain::CardEvent;
/// #[derive(Debug)]
/// struct Cards;
///
/// impl Block for Cards {
///     const NAME: &'static str = "Cards";
/// }
///
/// impl Stream for Cards {
///     type Event = CardEvent;
///     type Context = ();
///     type Rejection = Never;
/// }
///
/// impl UnguardedStream for Cards {}
///
/// Model::builder("Bank").stream(Cards);
/// ```
pub trait UnguardedStream: Stream<Context = (), Rejection = Never> {}

impl<St: UnguardedStream> ValidatesStream<St> for St {
    fn validate(&self, _: &ReadRequest<'_>, _: Option<&Entry<St>>) -> Result<(), Never> {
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

/// How a registration lowers into its spec, and why no other crate can
/// implement one (the sealed-trait pattern: the trait is public, the module
/// that holds it is not).
pub(crate) mod sealed {
    use crate::dynamic::{StreamSpec, ViewSpec};

    pub trait LowersView {
        fn lower(self) -> ViewSpec;
    }

    pub trait LowersStream {
        fn lower(self) -> StreamSpec;
    }
}

/// What [`ModelBuilder::view`](crate::model::ModelBuilder::view) registers:
/// a view that judges its own reads (`.view(AccountSummary)`), as every
/// [`UnguardedView`] does (`.view(LargeMovements)`), or a view with its
/// validator (`.view(V.validated_by(make))`).
/// A view that guards its reads (its `Context` or its `Rejection` is not
/// `()` or `Never`) is registered only with a validator.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a view a model registers as it is",
    label = "a view that guards its reads is registered with its validator",
    note = "a view that declares a `context` or a `rejection` judges its own reads (`impl ValidatesView<{Self}> for {Self}`), or comes with its validator: `.view({Self}.validated_by(make))`; one that declares neither says `impl UnguardedView for {Self} {{}}`"
)]
pub trait ViewRegistration: sealed::LowersView {}

impl<T: sealed::LowersView> ViewRegistration for T {}

/// A view that judges its own reads, the one value every run shares: an
/// [`UnguardedView`] has no validator to run, as upstream runs none for a
/// view nothing guards and no layer validates.
impl<V: View + ValidatesView<V>> sealed::LowersView for V {
    fn lower(self) -> ViewSpec {
        let view = Rc::new(self);
        let guard = view_guard::<V, V>(move |_| Rc::clone(&view));
        if guard.guarded() { view_spec::<V>().guarded(guard) } else { view_spec::<V>() }
    }
}

impl<V: View> sealed::LowersView for Validated<V, Val> {
    fn lower(self) -> ViewSpec {
        view_spec::<V>().guarded(self.guard)
    }
}

/// What [`ModelBuilder::stream`](crate::model::ModelBuilder::stream)
/// registers: a stream that judges its own reads (`.stream(AccountCard)`),
/// as every [`UnguardedStream`] does, or a stream with its validator, as
/// [`ViewRegistration`] is a view's.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a stream a model registers as it is",
    label = "a stream that guards its reads is registered with its validator",
    note = "a stream that declares a `context` or a `rejection` judges its own reads (`impl ValidatesStream<{Self}> for {Self}`), or comes with its validator: `.stream({Self}.validated_by(make))`; one that declares neither says `impl UnguardedStream for {Self} {{}}`"
)]
pub trait StreamRegistration: sealed::LowersStream {}

impl<T: sealed::LowersStream> StreamRegistration for T {}

/// A stream that judges its own reads, as a view that does is lowered.
impl<St: Stream + ValidatesStream<St>> sealed::LowersStream for St {
    fn lower(self) -> StreamSpec {
        let stream = Rc::new(self);
        let guard = stream_guard::<St, St>(move |_| Rc::clone(&stream));
        if guard.guarded() { stream_spec::<St>().guarded(guard) } else { stream_spec::<St>() }
    }
}

impl<St: Stream> sealed::LowersStream for Validated<St, EntryVal> {
    fn lower(self) -> StreamSpec {
        stream_spec::<St>().guarded(self.guard)
    }
}

/// The guard the view `V` declares, with the validator each run builds
/// with `make`, lowered.
pub(crate) fn view_guard<V: View, H: ValidatesView<V>>(
    make: impl Fn(&mut Resources) -> Rc<H> + 'static,
) -> ReadGuard<Val> {
    declared::<V::Context, V::Rejection, Val>().validator(move |resources| {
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

/// The guard the stream `St` declares, with the validator each run builds
/// with `make`, lowered.
pub(crate) fn stream_guard<St: Stream, H: ValidatesStream<St>>(
    make: impl Fn(&mut Resources) -> Rc<H> + 'static,
) -> ReadGuard<EntryVal> {
    declared::<St::Context, St::Rejection, EntryVal>().validator(move |resources| {
        let handler = make(resources);
        let validate: Validate<EntryVal> = Rc::new(move |request, latest, services| {
            Ok(judged::<St::Context>(St::NAME, request, services, |read| {
                let latest = match latest {
                    None => None,
                    Some(entry) => Some(
                        entries_of::<St>(std::slice::from_ref(entry)).pop().ok_or_else(|| {
                            Defect::new(format!("{}'s latest entry is of another type", St::NAME))
                        })?,
                    ),
                };
                Ok(handler.validate(read, latest.as_ref()).map_err(Val::new))
            }))
        });
        Ok(validate)
    })
}

/// What a typed view or stream declares: the request contexts `X`, and
/// rejections unless `R` is [`Never`].
fn declared<X: Context, R: 'static, S>() -> ReadGuard<S> {
    let guard = X::declared().into_iter().fold(ReadGuard::new(), ReadGuard::context);
    if TypeId::of::<R>() == TypeId::of::<Never>() { guard } else { guard.rejects() }
}

/// How a typed validator judges a read of the view or the stream `name`
/// sent with `services`: `judge` decides it over the read with its
/// contexts `X`, or dies.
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
