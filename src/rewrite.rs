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
//!
//! Through a host, each returns a receipt, and is refused where it would break the instance's
//! rules or lose its state; a compaction's implementation archives what its roll-up replaces:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::host::{Caller, Host, HostError};
//! # use alchemy_domain_test::rewrite::{Batch, CompactReceipt, Compaction, CompactionLossy, Compacts};
//! # use alchemy_domain_test::rewrite::{InvariantBroken, RewriteOptions, RewriteReceipt};
//! # use bank_domain::*;
//! # use std::cell::Cell;
//! # use std::rc::Rc;
//! /// Counts the events each compaction archives, before they are removed.
//! struct Archive(Rc<Cell<usize>>);
//!
//! impl Compacts<BringForward> for Archive {
//!     fn archive(&self, batch: &Batch<'_, Account>) -> Result<(), Defect> {
//!         self.0.set(self.0.get() + batch.events.len());
//!         Ok(())
//!     }
//! }
//!
//! /// Replaces an account's history with nothing, which loses its state.
//! #[derive(Debug, Block)]
//! struct ForgetEverything;
//!
//! impl Compaction for ForgetEverything {
//!     type Aggregate = Account;
//!     fn rollup(_: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
//!         Vec::new()
//!     }
//! }
//!
//! impl Compacts<ForgetEverything> for ForgetEverything {}
//!
//! #[story]
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let archived = Rc::new(Cell::new(0));
//!     let archive = archived.clone();
//!     let bank = Model::builder("Bank")
//!         .aggregate(Account)
//!         .rewrite::<RestateBalances>()
//!         .compaction(BringForward, move |_| Archive(archive.clone()))
//!         .compaction(ForgetEverything, |_| ForgetEverything)
//!         .build()?;
//!     let host = Host::builder(bank).provide(CurrentActor::Customer("sam")).build()?;
//!     let a1 = Account::at("a-1");
//!     host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })?;
//!     host.send(DepositMoney { account_id: "a-1", amount: 100 })?;
//!
//!     // Under an id, a rewrite runs once on its instance: run again, it answers its first receipt.
//!     let restate = || RestateBalances { balance_after: 90 };
//!     let once = || RewriteOptions::id("restate-1");
//!     let receipt: RewriteReceipt = host.rewrite_with(&a1, restate(), once(), &Caller::new())?;
//!     assert_eq!((receipt.rewrite_id.as_str(), receipt.changed), ("restate-1", 1));
//!     assert_eq!(host.rewrite_with(&a1, restate(), once(), &Caller::new())?, receipt);
//!     // One that would overdraw the account is refused, and changes nothing.
//!     let overdrawn = host.rewrite(&a1, RestateBalances { balance_after: -10 });
//!     assert!(matches!(overdrawn, Err(HostError::InvariantBroken(InvariantBroken { invariant, .. }))
//!         if invariant == "NeverOverdrawn"));
//!
//!     let lossy = host.compact(&a1, ForgetEverything);
//!     assert!(matches!(lossy, Err(HostError::Lossy(CompactionLossy { compaction, .. }))
//!         if compaction == "ForgetEverything"));
//!     let compacted: CompactReceipt = host.compact(&a1, BringForward)?;
//!     assert_eq!((compacted.compacted, archived.get()), (2, 2));
//!     Ok(())
//! }
//! ```

mod compaction;

pub(crate) use compaction::compaction_spec;
pub use compaction::{Batch, CompactReceipt, Compaction, CompactionLossy, Compacts};

use crate::Block;
use crate::block::{Name, StreamRef};
use crate::definition::BlockKind;
use crate::dynamic::{RewriteSpec, Val};
use crate::message::{Variants, typed};
use crate::{Aggregate, Envelope, Message};
use std::fmt;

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
#[non_exhaustive]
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
