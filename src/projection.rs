//! Projections: what a model hands outside itself. A projection consumes
//! events into a store it owns (a table, an index, a
//! [`Stream`](crate::stream::Stream)), in order per key, and never sends
//! commands: replaying it must never act on the world again.
//!
//! Ported from upstream's Projection.ts, run as InMemory.ts runs it in a
//! story: a projection is a read, which orders nothing.
//!
//! # Examples
//!
//! A projection that writes each account's balance to a stream, which a
//! client reads by key, and follows the rewrites of what it was given:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::DefinitionError;
//! # use bank_domain::{Account, AccountEvent, RestateBalances};
//! use alchemy_domain_test::message::Variants;
//! use alchemy_domain_test::projection::{Projection, Projects, RewriteChange, Rewrites, Rewritten};
//! use alchemy_domain_test::stream::{Stream, StreamWrites};
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct BalanceChanged { balance: i64 }
//!
//! #[derive(Debug, Stream)]
//! #[stream(event = BalanceChanged)]
//! struct Balances;
//!
//! #[derive(Debug, Projection)]
//! #[projection(sources(Account), rewrites(Account), writes(Balances))]
//! struct BalanceFeed;
//!
//! fn balance(event: &AccountEvent) -> Option<BalanceChanged> {
//!     let balance = event.balance_after()?;
//!     Some(BalanceChanged { balance })
//! }
//!
//! impl Projects<Account> for BalanceFeed {
//!     const ON: Variants<AccountEvent> = variants![AccountEvent::MoneyDeposited, AccountEvent::MoneyWithdrawn];
//!
//!     fn project(&mut self, input: &Fold<'_, Account>, writes: &mut StreamWrites) -> Result<(), Defect> {
//!         if let Some(entry) = balance(input.event) {
//!             writes.append(Balances, entry);
//!         }
//!         Ok(())
//!     }
//! }
//!
//! impl Rewrites<Account> for BalanceFeed {
//!     /// The entry as the movement now reads, or none for one that is gone.
//!     fn rewrite(&mut self, input: &Rewritten<'_, Account>, writes: &mut StreamWrites) -> Result<(), Defect> {
//!         let next = match input.change {
//!             RewriteChange::Added { event, .. } | RewriteChange::Replaced { after: event, .. } => {
//!                 balance(event)
//!             }
//!             RewriteChange::Removed { .. } => None,
//!         };
//!         writes.replace(Balances, next);
//!         Ok(())
//!     }
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let bank = Model::builder("Bank")
//!         .aggregate(Account)
//!         .rewrite::<RestateBalances>()
//!         .projection(|_| BalanceFeed)
//!         .stream(Balances);
//!     let a1 = Account::at("a-1");
//!     Story::new()
//!         .given(&a1, [
//!             AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "t-1" },
//!             AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
//!         ])
//!         .peek(Balances, "a-1", BalanceChanged { balance: 100 })
//!         .rewrite(&a1, RestateBalances { balance_after: 90 })
//!         .peek(Balances, "a-1", BalanceChanged { balance: 90 })
//!         .check_on(&InMemory::new(bank.build()?));
//!     Ok(())
//! }
//! ```

use crate::Block;
use crate::Defect;
use crate::Envelope;
use crate::Fold;
use crate::aggregate::Ref;
use crate::message::Variants;
use crate::stream::StreamWrites;
use crate::view::{Source, To};

mod bound;
pub(crate) mod sealed;

pub(crate) use bound::projection_spec;

/// Declares a [`Projection`](trait@Projection) as `#[projection(..)]` says:
/// the `sources` it consumes, the ones whose rewrites it follows
/// (`rewrites`, each listed in its `sources` too) and the streams it
/// `writes`; whether it `batches`; and its `name`, the type's unless it says,
/// as its [`Block`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::projection::{Projection, Projects};
/// # use alchemy_domain_test::stream::StreamWrites;
/// # use bank_domain::Account;
/// /// How many events each account recorded, kept nowhere.
/// #[derive(Debug, Projection)]
/// #[projection(sources(Account))]
/// struct Tally;
///
/// impl Projects<Account> for Tally {
///     fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
///         Ok(())
///     }
/// }
///
/// Model::builder("Bank").aggregate(Account).projection(|_| Tally);
/// ```
///
/// Its sources are a list, each a type:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::projection::Projection;
/// # use bank_domain::Account;
/// #[derive(Debug, Projection)]
/// #[projection(sources = Account)]
/// struct Tally;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Projection;

/// Consumes events into a store it owns: a database, a search index, or a
/// [`Stream`](crate::stream::Stream). It holds its store, as a policy holds
/// its ports, and implements [`Projects`] for each source it lists.
///
/// Inputs are routed to keys and handled in order per key: one at a time, or
/// a batch at a time when it [`Batches`]. Upstream runs a projection at least
/// once per input, so its writes should be idempotent (an upsert keyed by the
/// envelope's stream and `seq` is). A story hands each input over exactly
/// once. Each run of the model (each order a story explores) builds its own
/// projection with the model's factory, so a store taken from the run's
/// [`Resources`](crate::model::Resources) is that run's.
///
/// History (a story's `given`) reaches projections, as it reaches views.
///
/// [`#[derive(Projection)]`](macro@Projection) declares it from its lists.
/// See [the module's example](crate::projection#examples).
pub trait Projection: Block + Sized + 'static {
    /// The sources it consumes, each one it implements [`Projects`] for, as a
    /// tuple of up to twelve: `(Wallet,)`. What a projection consumes is a
    /// fact of its type, not of a value.
    type Sources: sealed::ProjectedBy<Self>;
    /// The ones of its `Sources` whose rewrites it follows, each one it
    /// implements [`Rewrites`] for: `()` for none.
    type Rewrites: sealed::FollowedBy<Self>;
    /// The streams it writes: `(WalletCard,)`, or `()` for none.
    type Writes: sealed::Streams;
    /// `Self` when it is handed its inputs in batches and implements
    /// [`Batches`], or `()` for one input at a time.
    type Batches: sealed::Batching<Self>;
}

/// How a projection handed its inputs in batches ends each run of them
/// (upstream's `batch` option, its `handle` handed an array). Declared
/// `#[projection(.., batches)]` and registered with
/// [`projection_in_batches`](crate::model::ModelBuilder::projection_in_batches),
/// it is handed up to that many of a key's inputs at once: each to its
/// `project` (or `rewrite`), in key order whatever its source, then
/// `flush` once per run of one kind. It gathers in a field what `project`
/// gives, and writes it all in `flush`.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::DefinitionError;
/// # use bank_domain::{Account, AccountEvent};
/// use alchemy_domain_test::projection::{Batches, Projection, Projects};
/// use alchemy_domain_test::stream::StreamWrites;
/// use std::cell::RefCell;
/// use std::rc::Rc;
///
/// /// Each run written, as the balances it gathered.
/// type Written = RefCell<Vec<Vec<i64>>>;
///
/// #[derive(Debug, Projection)]
/// #[projection(sources(Account), batches)]
/// struct Balances {
///     run: Vec<i64>,
///     written: Rc<Written>,
/// }
///
/// impl Projects<Account> for Balances {
///     fn project(&mut self, input: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
///         self.run.extend(input.event.balance_after());
///         Ok(())
///     }
/// }
///
/// impl Batches for Balances {
///     fn flush(&mut self) -> Result<(), Defect> {
///         self.written.borrow_mut().push(std::mem::take(&mut self.run));
///         Ok(())
///     }
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let bank = Model::builder("Bank").aggregate(Account).projection_in_batches(10, |r| Balances {
///         run: Vec::new(),
///         written: r.shared(),
///     });
///     Story::new()
///         .given(&Account::at("a-1"), [
///             AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "t-1" },
///             AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
///             AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
///         ])
///         .resource::<Written>(|written| *written.borrow() == [vec![100, 150]])
///         .check_on(&InMemory::new(bank.build()?));
///     Ok(())
/// }
/// ```
///
/// One declared `batches` implements it:
///
/// ```compile_fail,E0277
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::projection::{Projection, Projects};
/// # use alchemy_domain_test::stream::StreamWrites;
/// # use bank_domain::Account;
/// #[derive(Debug, Projection)]
/// #[projection(sources(Account), batches)]
/// struct Tally;
///
/// impl Projects<Account> for Tally {
///     fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
///         Ok(())
///     }
/// }
/// ```
///
/// and one that implements it is declared `batches`; the compiler says so as
/// a type mismatch on `Projection::Batches`, which means the flag is missing:
///
/// ```compile_fail,E0271
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::projection::{Batches, Projection, Projects};
/// # use alchemy_domain_test::stream::StreamWrites;
/// # use bank_domain::Account;
/// #[derive(Debug, Projection)]
/// #[projection(sources(Account))]
/// struct Tally;
///
/// impl Projects<Account> for Tally {
///     fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
///         Ok(())
///     }
/// }
///
/// impl Batches for Tally {
///     fn flush(&mut self) -> Result<(), Defect> {
///         Ok(())
///     }
/// }
/// ```
pub trait Batches: Projection<Batches = Self> {
    /// End a run of inputs: write what it gathered from them.
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`, none
    /// of the run's stream writes land, and the run builds the projection
    /// afresh before it hands it anything else.
    fn flush(&mut self) -> Result<(), Defect>;
}

/// How a projection consumes one source's events.
/// See [the module's example](crate::projection#examples).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not project `{S}`",
    label = "`{Self}` does not implement `Projects<{S}>`",
    note = "a projection's `Sources` lists only the sources it implements `Projects` for"
)]
pub trait Projects<S: Source>: Projection {
    /// The variants of the source's events it consumes (upstream's `on`):
    /// every one, unless said otherwise:
    /// `const ON: Variants<AccountEvent> = variants![AccountEvent::Opened];`.
    /// A rewrite reaches it only through these.
    const ON: Variants<S::Event> = Variants::ALL;

    /// The keys (and routes) an input goes to, given the source's state after
    /// the event (a view's, or `()` for an aggregate): the source's id, unless
    /// said otherwise. Routes to one key share the key's position.
    fn keys(source: &Ref<S>, _event: &S::Event, _state: &S::State) -> Vec<To> {
        vec![To::key(source.id())]
    }

    /// Handle one input: write it to the store, append to the streams the
    /// projection writes (`writes.append(WalletCard, ..)`), or replace
    /// what it appended for the input (`writes.replace(WalletCard, ..)`).
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`.
    fn project(&mut self, input: &Fold<'_, S>, writes: &mut StreamWrites) -> Result<(), Defect>;
}

/// How a projection follows a rewrite of one source's events: upstream's
/// `rewrite` handler. A projection given events that a rewrite in the model
/// changes needs one, listed in its `Sources` and its `Rewrites`: a
/// rewrite that changes an input it was given fails the story without it.
/// See [the module's example](crate::projection#examples).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not follow the rewrites of `{S}`",
    label = "`{Self}` does not implement `Rewrites<{S}>`",
    note = "a projection's `Rewrites` lists only the sources it implements `Rewrites` for"
)]
pub trait Rewrites<S: Source>: Projects<S> {
    /// Follow one input the projection was given earlier, which a rewrite
    /// has since changed (its event, the state of the view it came from, or
    /// its routes to this key) or removed: overwrite a row, remove it, adjust
    /// a total, or keep it. Replace what was appended to a stream for the
    /// input with `writes.replace(WalletCard, ..)` (no events removes them),
    /// or append more for it with `writes.append(WalletCard, ..)`. Each is a
    /// new row of the key's input log, an input per route the key had or has.
    /// (An event a rewrite newly gives this key is an ordinary input, for
    /// `project`, as upstream's InMemory.ts `reviseIntake` takes it.)
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`.
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, S>,
        writes: &mut StreamWrites,
    ) -> Result<(), Defect>;
}

/// How a rewrite changed an input on one route of a key.
/// See [the module's example](crate::projection#examples).
#[derive(Clone, Copy, Debug)]
pub enum RewriteChange<'a, E, S> {
    /// The rewrite moved an event onto this route where the key did not have it before.
    Added {
        /// The event as it is now.
        event: &'a E,
        /// The source's state after the event as it is now.
        state: &'a S,
    },
    /// The event remained on this route with a changed event or source state.
    Replaced {
        /// The event as the projection was given it.
        before: &'a E,
        /// The event as it is now.
        after: &'a E,
        /// The source's state after the event as it is now.
        state: &'a S,
    },
    /// The key is no longer given this event on this route.
    Removed {
        /// The event as the projection was given it.
        before: &'a E,
    },
}

impl<'a, E, S> RewriteChange<'a, E, S> {
    /// The event as the projection was given it, if this route had it before.
    #[must_use]
    pub const fn before(&self) -> Option<&'a E> {
        match self {
            RewriteChange::Added { .. } => None,
            RewriteChange::Replaced { before, .. } | RewriteChange::Removed { before } => {
                Some(*before)
            }
        }
    }

    /// The event as it is now, if this route still has it.
    #[must_use]
    pub const fn after(&self) -> Option<&'a E> {
        match self {
            RewriteChange::Added { event, .. } => Some(*event),
            RewriteChange::Replaced { after, .. } => Some(*after),
            RewriteChange::Removed { .. } => None,
        }
    }

    /// The source's state after the event as it is now, if this route still has it.
    #[must_use]
    pub const fn state(&self) -> Option<&'a S> {
        match self {
            RewriteChange::Added { state, .. } | RewriteChange::Replaced { state, .. } => {
                Some(*state)
            }
            RewriteChange::Removed { .. } => None,
        }
    }
}

/// One input a projection was given earlier, whose history has since been
/// rewritten (upstream's `Projection.Rewritten`).
/// See [the module's example](crate::projection#examples).
#[derive(Debug)]
#[non_exhaustive]
pub struct Rewritten<'a, S: Source> {
    /// The key the input was routed to.
    pub key: &'a str,
    /// The route named in `keys` it took, if any.
    pub route: Option<&'a str>,
    /// The aggregate instance (or the view key) the event came from.
    pub source: &'a Ref<S>,
    /// Where the event was recorded, as the projection was given it.
    pub envelope: Envelope<'a>,
    /// What changed for this route: added to it, replaced on it, or removed from it.
    pub change: RewriteChange<'a, S::Event, S::State>,
    /// The row's place in its key's input log, from 1: after every input the
    /// key was given before the rewrite (routes share it).
    pub position: u64,
}
