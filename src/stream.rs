//! Streams: keyed, append-only logs, one ordered list of entries per key,
//! which a projection writes and clients read by key (upstream's
//! Stream.ts).

use crate::Block;
use crate::Message;
use crate::Timestamp;
use crate::block::Name;
use crate::context::Context;
use crate::dynamic::{EntryVal, StreamSpec, Val};
use crate::read::sealed::StreamRegistration;
use crate::read::{Validated, Validates, stream_guard};
use crate::resources::Resources;
use crate::runtime::DeliveryId;
use std::any::TypeId;
use std::collections::BTreeMap;
use std::fmt;
use std::rc::Rc;

/// Declares a [`Stream`](trait@Stream) as `#[stream(..)]` says: its
/// `event`; the `context` and `rejection` that guard its reads, `()` and
/// [`Infallible`](std::convert::Infallible) unless it says; and its `name`, the
/// type's unless it says, as its [`Block`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::stream::Stream;
/// # use bank_domain::{CardEvent, CurrentActor, NotOwner};
/// #[derive(Debug, Stream)]
/// #[stream(event = CardEvent, context = CurrentActor, rejection = NotOwner)]
/// struct AccountCard;
///
/// assert_eq!(AccountCard::NAME, "AccountCard");
/// ```
///
/// It declares its events:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::stream::Stream;
/// #[derive(Debug, Stream)]
/// #[stream(name = "Cards")]
/// struct AccountCard;
/// ```
///
/// A guard it does not have is left out, not written as the default
/// (`context = ()` or `rejection = Infallible` is refused):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::stream::Stream;
/// # use std::convert::Infallible;
/// # use bank_domain::{CardEvent, CurrentActor};
/// #[derive(Debug, Stream)]
/// #[stream(event = CardEvent, context = CurrentActor, rejection = Infallible)]
/// struct AccountCard;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Stream;

/// A keyed, append-only log: one ordered list of entries per key. A
/// projection writes it (the one that lists it in its `writes`), and it is
/// read by its key: its latest entry is its current value.
///
/// [`#[derive(Stream)]`](macro@Stream) declares it from what differs from
/// the defaults; an impl by hand says every item, and its name in an
/// `impl Block`. One that declares no request context and no rejection is
/// one anyone reads, registered as it is:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::stream::Stream;
/// # use std::convert::Infallible;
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
///     type Rejection = Infallible;
/// }
///
/// Model::builder("Bank").stream(Cards);
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a stream",
    label = "`{Self}` does not implement `Stream`",
    note = "a stream is a type that implements `Stream`, as `#[derive(Stream)]` with `#[stream(event = ..)]` declares one"
)]
pub trait Stream: Block + 'static {
    /// The events its entries may be.
    type Event: Message;
    /// The request contexts a client's read of it is sent with, which its
    /// validator reads (upstream's `middleware`): `()` for none.
    type Context: Context;
    /// What its validator refuses a client's read with (upstream's
    /// `rejects`): [`Infallible`](std::convert::Infallible) for none. A stream that
    /// declares a context or a rejection guards its reads: a model takes it
    /// judging its own reads, or with its validator
    /// ([`validated_by`](Self::validated_by)).
    type Rejection: Message;

    /// It, with the validator that judges each client's read of it, which
    /// each run of the model builds afresh with `make` over its
    /// [`Resources`], for a model to register:
    /// `.stream(St.validated_by(make))`.
    /// A stream that judges its own reads is registered as it is.
    fn validated_by<H: Validates<Entry<Self>>>(
        self,
        make: impl Fn(&mut Resources) -> H + 'static,
    ) -> impl StreamRegistration
    where
        Self: Sized,
    {
        Validated::<Self, EntryVal>::new(stream_guard(move |resources| Rc::new(make(resources))))
    }
}

/// One entry of a stream key: the event appended, and where it sits.
pub struct Entry<St: Stream> {
    /// The event the projection appended to the key.
    pub event: St::Event,
    /// Its number on the key, from 1.
    pub seq: u64,
    /// When the input it was appended for was recorded.
    pub at: Timestamp,
}

impl<St: Stream> Clone for Entry<St> {
    fn clone(&self) -> Self {
        Entry { event: self.event.clone(), seq: self.seq, at: self.at }
    }
}
impl<St: Stream> fmt::Debug for Entry<St> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("event", &self.event)
            .field("seq", &self.seq)
            .field("at", &self.at)
            .finish()
    }
}
impl<St: Stream> PartialEq for Entry<St> {
    fn eq(&self, other: &Self) -> bool {
        self.event == other.event && self.seq == other.seq && self.at == other.at
    }
}

/// A typed stream as a model lists it: its name, and its type. A model
/// lists one type per name, and the runtime writes a stream only for a
/// projection that lists that type in its `writes`.
pub(crate) fn stream_spec<St: Stream>() -> StreamSpec {
    StreamSpec { ty: Some(TypeId::of::<St>()), ..StreamSpec::new(St::NAME) }
}

/// Every key of every stream.
pub(crate) type EntryLog = BTreeMap<(Name, String), Vec<EntryVal>>;

/// What the runtime keeps of each stream key besides its entries: the last
/// `seq` given out, and the input each entry was appended for.
#[derive(Default)]
pub(crate) struct KeyMeta {
    pub top: u64,
    pub from: Vec<Rc<DeliveryId>>,
}

pub(crate) type EntryMeta = BTreeMap<(Name, String), KeyMeta>;

/// One write to a stream, until the runtime applies it to the input's key.
pub(crate) enum Write {
    /// An entry appended for the input.
    Append { stream: StreamSpec, event: Val },
    /// The events that take the place of the entries appended for the input.
    Replace { stream: StreamSpec, events: Vec<Val> },
}

/// What a projection's handler writes to the streams it lists in its
/// `writes`, on the key of the input it handles (upstream's `Stream.append`
/// and `Stream.rewrite`, Stream.ts): either handler may do either, as
/// upstream's may. The runtime applies them in order once the handler is
/// done; a write to a stream the projection does not list in its `writes`
/// fails the story.
#[derive(Default)]
pub struct StreamWrites {
    pub(crate) pending: Vec<Write>,
}

impl fmt::Debug for StreamWrites {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamWrites").finish_non_exhaustive()
    }
}

impl StreamWrites {
    /// Append an entry to a stream, for the input being handled. In a
    /// `rewrite` handler it comes after every entry the key has, appended
    /// for the input rewritten.
    pub fn append<St: Stream>(&mut self, _: St, event: St::Event) -> &mut Self {
        self.append_to(&stream_spec::<St>(), Val::new(event))
    }

    /// [`append`](Self::append), to a stream as a model defined at run time names it.
    pub(crate) fn append_to(&mut self, stream: &StreamSpec, event: Val) -> &mut Self {
        self.pending.push(Write::Append { stream: stream.clone(), event });
        self
    }

    /// Replace what was appended to a stream for the input being handled
    /// (upstream's `Stream.rewrite`; `reviseEntries`, Platform.ts): each
    /// entry takes the next of `events` and keeps its `seq`, an entry with no
    /// event left is removed, and an event with no entry left is appended. No
    /// events removes every entry appended for the input. In a `rewrite`
    /// handler, for the input rewritten; in a `project` handler, for the
    /// input being handled: what it appended before, routes included.
    pub fn replace<St: Stream>(
        &mut self,
        _: St,
        events: impl IntoIterator<Item = St::Event>,
    ) -> &mut Self {
        self.replace_in(&stream_spec::<St>(), events.into_iter().map(Val::new).collect())
    }

    /// [`replace`](Self::replace), on a stream as a model defined at run time names it.
    pub(crate) fn replace_in(&mut self, stream: &StreamSpec, events: Vec<Val>) -> &mut Self {
        self.pending.push(Write::Replace { stream: stream.clone(), events });
        self
    }

    /// How many writes are waiting to be applied.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    /// Nothing is waiting to be applied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// A stream key's entries, as `St`'s: only the model's stream of `St`'s
/// name, of `St`'s type, is written under it.
pub(crate) fn entries_of<St: Stream>(log: &[EntryVal]) -> Vec<Entry<St>> {
    log.iter()
        .filter_map(|entry| {
            Some(Entry {
                event: entry.event.downcast_ref::<St::Event>()?.clone(),
                seq: entry.seq,
                at: entry.at,
            })
        })
        .collect()
}
