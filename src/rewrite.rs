//! Rewrites and compactions: changes to the events an aggregate instance has
//! already recorded. A rewrite keeps, replaces or removes stored events (to
//! remove personal data, or correct what should never have been stored); a
//! compaction replaces an instance's history with a roll-up of its state.
//!
//! Ported from upstream's Rewrite.ts and Compaction.ts, run as InMemory.ts
//! runs them: a rewrite refolds the instance and rebuilds every view and
//! projection built from it, a compaction tells them nothing but its roll-up.
//!
//! # Examples
//!
//! A rewrite that forgets an account's owner, and a compaction that brings
//! its balance forward:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::message::Variants;
//! # use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite};
//! # use bank_domain::{Account, AccountEvent, AccountHolder, AccountState, DeleteAccount, Holder, Open, Today};
//! # fn opened(owner: &str) -> AccountEvent {
//! #     AccountEvent::AccountOpened { customer_id: owner.into(), owner: owner.into(), tax_id: Redacted::new(format!("tax-{owner}").into()) }
//! # }
//! # #[story]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! #[derive(Clone, Debug, PartialEq, Message, Block)]   // a rewrite and a compaction are named by `#[derive(Block)]`
//! pub struct ForgetOwner { pub customer_id: Str }
//!
//! impl Rewrite for ForgetOwner {
//!     type Aggregate = Account;
//!     const CHANGES: Variants<AccountEvent> =              // the variants it may change
//!         variants![AccountEvent::AccountOpened, AccountEvent::BalanceBroughtForward];
//!     fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
//!         Some(match event {
//!             AccountEvent::AccountOpened { customer_id, tax_id, .. } if *customer_id == self.customer_id => {
//!                 AccountEvent::AccountOpened { customer_id: customer_id.clone(), owner: Str::default(), tax_id: tax_id.clone() }
//!             }
//!             AccountEvent::BalanceBroughtForward { account: AccountState::Open(open) } if open.customer_id == self.customer_id => {
//!                 AccountEvent::BalanceBroughtForward { account: AccountState::Open(Open { owner: Str::default(), ..open.clone() }) }
//!             }
//!             other => other.clone(),
//!         })
//!     }
//! }
//!
//! #[derive(Debug, Block)]
//! pub struct BringForward;
//!
//! impl Compaction for BringForward {
//!     type Aggregate = Account;
//!     fn rollup(account: &AccountState, _id: &str, _version: u64) -> Vec<AccountEvent> {
//!         vec![AccountEvent::BalanceBroughtForward { account: account.clone() }]   // the whole state
//!     }
//! }
//!
//! impl Compacts<BringForward> for BringForward {}  // archives nowhere; another type's `archive` keeps what it replaces
//!
//! let bank = Model::builder("Bank")
//! #   .aggregate(Account)
//! #   .view(AccountHolder)
//!     .rewrite::<ForgetOwner>()                    // a rewrite's value is its input: named by type
//!     .rewrite::<DeleteAccount>()                  // const DELETES: bool = true;
//!     .compaction(BringForward, |_| BringForward)  // or |r| Archive { bucket: r.shared() }, built per run
//!     .build()?;
//!
//! let sam = Account::at("sam-1");
//! Story::new()
//!     .given(&sam, [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
//!     .rewrite(&sam, ForgetOwner { customer_id: "sam" })
//!     .view(AccountHolder, "sam-1", Holder { owner: Some(Str::default()), balance: 100, folded: 2 })
//!     .compact(&sam, BringForward)
//!     .then(&sam, [AccountEvent::BalanceBroughtForward {
//!         account: AccountState::Open(Open {
//!             customer_id: "sam",
//!             owner: "",
//!             balance: 100,
//!             frozen: None,
//!             today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
//!         }),
//!     }])
//!     .check_on(&InMemory::new(bank));
//! # Ok(())
//! # }
//! ```

use crate::Block;
use crate::block::{Name, StreamRef};
use crate::definition::BlockKind;
use crate::dynamic::{BatchVal, CompactionHandler, CompactionSpec, Fault, RewriteSpec, Val};
use crate::message::{Variants, typed};
use crate::resources::Resources;
use crate::{Aggregate, Envelope};
use crate::{Defect, Message};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

/// A change to the events an aggregate instance has already recorded: the
/// value is the rewrite's input (whose data to remove, say). Each stored
/// event of the variants it [changes](Self::CHANGES) is kept, replaced by
/// another of the aggregate's events, or removed.
///
/// Running it changes the instance's stored events and state, then every
/// view and projection built from them: views are rebuilt, and a projection
/// is handed each input that changed ([`Rewrites`](crate::projection::Rewrites)).
/// A projection given none of the variants it changes, directly or through
/// a view, is not reached, and need not follow it.
/// Sequence numbers never change: a removed event leaves a gap. Policies and
/// sagas are not told, since what they did has already happened. A rewrite
/// that would leave the state breaking one of the aggregate's invariants is
/// refused, and nothing changes.
///
/// List it in the model (`.rewrite::<ForgetOwner>()`: a rewrite's value is
/// its input, so a call that is given none names it by its type), then run
/// it with a story's `rewrite` step or [`Effects::rewrite`](crate::Effects::rewrite).
/// It is named as [`#[derive(Block)]`](macro@crate::Block) names it.
/// See [the module's example](crate::rewrite#examples).
pub trait Rewrite: Message + Block {
    /// The aggregate whose instances it rewrites.
    type Aggregate: Aggregate;

    /// The variants of the aggregate's events it may change (upstream's
    /// rewrite `events`, a handler per event): `event` is given only those,
    /// and the others are kept. Every variant, unless said otherwise:
    /// `const CHANGES: Variants<AccountEvent> = variants![AccountEvent::Opened];`.
    const CHANGES: Variants<<Self::Aggregate as Aggregate>::Event> = Variants::ALL;

    /// Whether it removes the instance (upstream's `delete: true`): every
    /// event, its state, and the commands scheduled on it. Its id is never
    /// reused for another history: a command sent to it afterwards starts
    /// from the initial state, at the version it had. A delete breaks no
    /// invariant, and `event` is not asked.
    const DELETES: bool = false;

    /// What it does with one stored event of the variants it changes, given
    /// the event's envelope: `Some` of the same event keeps it, `Some` of
    /// another replaces it, and `None` removes it. Every event is kept
    /// unless said otherwise. Pure: a rewrite that runs twice changes nothing
    /// the second time.
    fn event(
        &self,
        event: &<Self::Aggregate as Aggregate>::Event,
        _envelope: &Envelope<'_>,
    ) -> Option<<Self::Aggregate as Aggregate>::Event> {
        Some(event.clone())
    }
}

/// How a rewrite runs (upstream's `Rewrite.Options`): one options value for
/// a host's embedder, a story's `rewrite_with` step and a policy's or a
/// saga's `rewrite_with`. See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewriteOptions {
    /// Names the run on its instance. A run with an id the instance has
    /// already seen changes nothing and returns the first receipt. `None`:
    /// the caller's own (a story step's `story:<step>`, a policy's or a
    /// saga step's next id, a host's next derived one).
    pub rewrite_id: Option<String>,
}

impl RewriteOptions {
    /// Run under this id on its instance.
    #[must_use]
    pub fn id(rewrite_id: impl Into<String>) -> RewriteOptions {
        RewriteOptions { rewrite_id: Some(rewrite_id.into()) }
    }
}

/// What accepting a rewrite returns. The instance, and every view and
/// projection built from it, are rewritten by then.
/// See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewriteReceipt {
    /// The stream that was rewritten: `Account/a-1`.
    pub stream: StreamRef,
    /// Names this run on its instance.
    pub rewrite_id: String,
    /// How many stored events it replaced or removed.
    pub changed: u64,
}

/// The state a rewrite would leave breaks one of the aggregate's invariants,
/// so nothing was changed (upstream's `InvariantBroken`).
/// See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvariantBroken {
    /// The aggregate's name: `Account` of `Account/a-1`.
    pub aggregate: String,
    /// The id of the instance the rewrite would leave breaking the invariant.
    pub id: String,
    /// The name of the rewrite refused.
    pub rewrite: String,
    /// The name of the invariant the state it would leave breaks.
    pub invariant: String,
}

impl fmt::Display for InvariantBroken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} would leave {}/{} breaking its invariant '{}'",
            self.rewrite, self.aggregate, self.id, self.invariant
        )
    }
}

impl std::error::Error for InvariantBroken {}

/// What a compaction declares: the aggregate it compacts, and the roll-up
/// that replaces an instance's history with a few events that carry its
/// state, so its log stops growing (upstream's `Compaction.make`). A
/// compaction is a unit type, `struct BringForward;`, named by its value:
/// `.compact(&Account::at("a-1"), BringForward)`.
///
/// Where the events it replaces go, and when an instance compacts by
/// itself, is its implementation, as upstream's `toLayer` is: a type that
/// [`Compacts`] it, registered with
/// [`ModelBuilder::compaction`](crate::model::ModelBuilder::compaction).
///
/// Views and projections keep what they already built: a compaction tells
/// them nothing but the roll-up events, which they receive like any other
/// (and policies never do). A view key that already folded the events the
/// roll-up replaces never folds the roll-up.
///
/// It is named as [`#[derive(Block)]`](macro@crate::Block) names it.
/// See [the module's example](crate::rewrite#examples).
pub trait Compaction: Block + Sized + 'static {
    /// The aggregate whose instances it compacts.
    type Aggregate: Aggregate;

    /// The events that stand in for an instance's whole history, from its
    /// current state, its id and its version. Folding them from the initial
    /// state must give that state back: a compaction that would lose
    /// anything is refused with [`CompactionLossy`].
    fn rollup(
        state: &<Self::Aggregate as Aggregate>::State,
        id: &str,
        version: u64,
    ) -> Vec<<Self::Aggregate as Aggregate>::Event>;
}

/// A model's implementation of the compaction `C`: where the events its
/// roll-up replaces go, and when an instance compacts by itself. Each run of
/// the model builds its own, so the store it archives to is that run's.
/// See [the module's example](crate::rewrite#examples).
pub trait Compacts<C: Compaction>: 'static {
    /// Keep the events the roll-up replaces, before they are removed:
    /// anywhere, or nowhere (the default). Upstream runs it at least once
    /// per run of events, so make its writes idempotent.
    ///
    /// # Errors
    /// A defect: the events stay, and the caller dies with it.
    fn archive(&self, _batch: &Batch<'_, C::Aggregate>) -> Result<(), Defect> {
        Ok(())
    }

    /// Compact an instance by itself once it holds more than this many
    /// events since it last compacted (upstream's `after: { events }`, an
    /// option of the compaction's implementation). Each instance checks after
    /// its own commits, so one that never commits again keeps its events.
    /// `None` (the default): it compacts only when asked to.
    fn after_events(&self) -> Option<u64> {
        None
    }
}

/// The events a compaction is about to remove, oldest first.
/// See [the module's example](crate::rewrite#examples).
#[derive(Debug)]
pub struct Batch<'a, A: Aggregate> {
    /// The instance being compacted.
    pub id: &'a str,
    /// Its stream: `Account/a-1`.
    pub stream: &'a str,
    /// Each event to remove, with where it was recorded, oldest first.
    pub events: Vec<(&'a A::Event, Envelope<'a>)>,
}

/// What accepting a compaction returns: the roll-up is committed, and the
/// events behind it are archived and removed. See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactReceipt {
    /// The stream that was compacted: `Account/a-1`.
    pub stream: StreamRef,
    /// The stream's version after the roll-up.
    pub version: u64,
    /// How many events the roll-up replaced.
    pub compacted: u64,
}

/// Folding the roll-up from the initial state did not give the instance's
/// state back, so nothing was compacted (upstream's `CompactionLossy`).
/// See [the module's example](crate::rewrite#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionLossy {
    /// The aggregate's name: `Account` of `Account/a-1`.
    pub aggregate: String,
    /// The id of the instance whose state the roll-up would change.
    pub id: String,
    /// The name of the compaction refused.
    pub compaction: String,
}

impl fmt::Display for CompactionLossy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} would change the state of {}/{}: folding its roll-up from initial does not give the state back",
            self.compaction, self.aggregate, self.id
        )
    }
}

impl std::error::Error for CompactionLossy {}

/// A rewrite or a compaction run on a model that does not list it: a defect
/// (upstream's `DefinitionError`), so the run dies or the story fails.
#[derive(Clone, Debug)]
pub(crate) struct Unlisted {
    pub model: String,
    /// `Rewrite` or `Compaction`.
    pub block: BlockKind,
    pub name: String,
    pub aggregate: String,
}

impl fmt::Display for Unlisted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DefinitionError: the model {} does not list the {} {} of {}",
            self.model, self.block, self.name, self.aggregate
        )
    }
}

pub(crate) fn rewrite_spec<R: Rewrite>() -> RewriteSpec {
    let mut spec = RewriteSpec::new(Name::of_static(R::NAME), <R::Aggregate as Block>::NAME).event(
        |input: &Val, event: &Val, envelope: &Envelope<'_>| {
            let input = typed::<R>(input, "a rewrite")?;
            let event = typed::<<R::Aggregate as Aggregate>::Event>(event, "an event")?;
            Ok(Ok(input.event(event, envelope).map(Val::new)))
        },
    );
    if let Some(tags) = R::CHANGES.tags() {
        spec = spec.changes(tags);
    }
    if R::DELETES {
        spec = spec.deletes(|_: &Val| true);
    }
    RewriteSpec { listing: spec.listing.typed::<R, R::Aggregate>(), ..spec }
}

struct BoundCompaction<C, H> {
    implementation: H,
    compaction: PhantomData<fn() -> C>,
}

impl<C: Compaction, H: Compacts<C>> CompactionHandler for BoundCompaction<C, H> {
    fn rollup(&self, state: &Val, id: &str, version: u64) -> Result<Vec<Val>, Fault> {
        let state = typed::<<C::Aggregate as Aggregate>::State>(state, "a state")?;
        Ok(C::rollup(state, id, version).into_iter().map(Val::new).collect())
    }

    fn archive(&self, batch: &BatchVal<'_>) -> Result<(), Defect> {
        let events = batch
            .events
            .iter()
            .map(|(event, envelope)| {
                typed::<<C::Aggregate as Aggregate>::Event>(event, "an event")
                    .map(|event| (event, *envelope))
            })
            .collect::<Result<_, _>>()
            .map_err(|fault| fault.to_string())?;
        self.implementation.archive(&Batch { id: batch.id, stream: batch.stream, events })
    }

    fn after_events(&self) -> Option<u64> {
        self.implementation.after_events()
    }
}

pub(crate) fn compaction_spec<C: Compaction, H: Compacts<C>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> CompactionSpec {
    let spec = CompactionSpec::new(
        Name::of_static(C::NAME),
        <C::Aggregate as Block>::NAME,
        move |resources| {
            let handler: Rc<dyn CompactionHandler> = Rc::new(BoundCompaction::<C, H> {
                implementation: make(resources),
                compaction: PhantomData,
            });
            Ok(handler)
        },
    );
    CompactionSpec { listing: spec.listing.typed::<C, C::Aggregate>(), ..spec }
}
