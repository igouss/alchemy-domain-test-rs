//! Write examples of how your domain model should behave as Rust tests, and
//! the rules it must always keep: [`Verify`] searches for the shortest
//! sequence of commands that breaks a rule, and prints it as a test to paste.
//!
//! Commands ask for a change, an aggregate decides it, and events record what
//! happened. A [`Story`] checks one example, and fails on any outcome no step
//! accounts for; a rule says what is always true.
//!
//! The crate ports the testing framework of `@alchemy.run/domain` (`Story`
//! and `Verify`), with the event-sourced domain kernel a story needs to run a
//! model in memory. With the feature `prove`, [`Verify`] also proves an
//! aggregate's rules, for every state and input, by running the same code
//! symbolically. A system that is not event-sourced (a CRUD service, an HTTP
//! API) is specified by the same stories of what its clients see, run on a
//! [`Driver`](driver::Driver) of it.
//!
//! The [`prelude`] is the crate's root, to glob: what a domain crate and its
//! tests write routinely. Everything else has one home, a module named for its
//! concept. A derive has its trait's name and path, so one `use` brings both.
//!
//! # Examples
//!
//! An account whose `Withdraw` forgets to check the balance: a story of it
//! passes, and [`Verify`] prints the one withdrawal that overdraws, as a story
//! that, pasted, fails on the rule.
//!
//! ```rust test_harness
//! use alchemy_domain_test::prelude::*;
//! use std::convert::Infallible;
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! pub enum AccountEvent { Deposited { amount: i64 }, Withdrew { amount: i64 } }
//!
//! #[derive(Clone, Debug, Default, PartialEq, Message)]
//! pub struct Balance { pub balance: i64 }
//!
//! #[derive(Debug, Block)]
//! pub struct Account;
//!
//! impl Aggregate for Account {
//!     type State = Balance;
//!     type Event = AccountEvent;
//!     type Commands = (Deposit, Withdraw);
//!     fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
//!         match event {
//!             AccountEvent::Deposited { amount } => Balance { balance: account.balance + amount },
//!             AccountEvent::Withdrew { amount } => Balance { balance: account.balance - amount },
//!         }
//!     }
//!     fn invariants() -> Vec<Invariant<Balance>> {
//!         vec![Invariant::new("NeverOverdrawn", rule!(|account| account.balance >= 0))]
//!     }
//! }
//!
//! #[derive(Clone, Debug, PartialEq, Message, Command)]
//! pub struct Deposit { pub account: String, pub amount: i64 }
//!
//! #[derive(Clone, Debug, PartialEq, Message, Command)]
//! pub struct Withdraw { pub account: String, pub amount: i64 }
//!
//! impl Handles<Deposit> for Account {
//!     fn target(deposit: &Deposit) -> String { deposit.account.clone() }
//!     fn decide(_: &Balance, deposit: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
//!         Ok(vec![AccountEvent::Deposited { amount: deposit.amount }])
//!     }
//! }
//!
//! impl Handles<Withdraw> for Account {
//!     fn target(withdraw: &Withdraw) -> String { withdraw.account.clone() }
//!     fn decide(_: &Balance, withdraw: &Withdraw, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
//!         Ok(vec![AccountEvent::Withdrew { amount: withdraw.amount }])   // the bug: no balance check
//!     }
//! }
//!
//! fn bank() -> Result<Model, DefinitionError> {
//!     Model::builder("Bank").aggregate(Account).build()
//! }
//!
//! #[test]
//! #[story]   // writes "a-1" as the String its field is
//! fn withdraws_what_was_deposited() -> Result<(), DefinitionError> {
//!     let account = Account::at("a-1");
//!     Story::new()
//!         .when(Deposit { account: "a-1", amount: 10 })
//!         .then(&account, [AccountEvent::Deposited { amount: 10 }])
//!         .when(Withdraw { account: "a-1", amount: 10 })
//!         .then(&account, [AccountEvent::Withdrew { amount: 10 }])
//!         .check_on(&InMemory::new(bank()?));
//!     Ok(())
//! }
//!
//! #[test]
//! #[story]
//! fn verify_finds_the_overdraft() -> Result<(), DefinitionError> {
//!     let bank = InMemory::new(bank()?);
//!     let failed = Verify::new(&bank)
//!         .commands([act(Deposit { account: "a-1", amount: 10 }), act(Withdraw { account: "a-1", amount: 30 })])
//!         .run()
//!         .expect_err("a withdrawal overdraws");
//!     let breach = failed.report().breaches().next().expect("a rule broken");
//!     assert_eq!(breach.sequence().to_string(), r#"Story::new()
//!     .when(Withdraw { account: "a-1", amount: 30 })
//!     .then(&Account::at("a-1"), [AccountEvent::Withdrew { amount: 30 }])
//!     .holds_rule("Account", "NeverOverdrawn")"#);
//!     let pasted = Story::new()
//!         .when(Withdraw { account: "a-1", amount: 30 })
//!         .then(&Account::at("a-1"), [AccountEvent::Withdrew { amount: 30 }])
//!         .holds_rule("Account", "NeverOverdrawn");
//!     let failure = pasted.outcome_on(&bank).expect_err("pasted, it fails on the rule");
//!     assert_eq!(failure.reason(), "Holds: Account.NeverOverdrawn (invariant) is broken after step 1: Account/a-1 is Balance { balance: -30 }");
//!     Ok(())
//! }
//! ```
//!
//! # Guides
//!
//! The guides say why the pieces are as they are, and how they fit: the
//! README lists them, in the package's `docs/`.

#![cfg_attr(docsrs, feature(doc_cfg))]

// The derives and `#[story]` name this crate `::alchemy_domain_test`, as a domain crate does.
extern crate self as alchemy_domain_test;

pub mod aggregate;
pub mod block;
pub mod context;
pub mod decision;
pub mod driver;
pub mod effects;
pub mod host;
pub mod message;
pub mod model;
pub mod prelude;
pub mod projection;
#[cfg(feature = "prove")]
#[cfg_attr(docsrs, doc(cfg(feature = "prove")))]
pub mod prove;
pub mod query;
pub mod read;
pub mod rewrite;
pub mod saga;
pub mod story;
pub mod stream;
pub mod symbolic;
pub mod telemetry;
pub mod time;
pub mod vault;
pub mod verify;
pub mod view;
#[cfg(feature = "wasm")]
#[cfg_attr(docsrs, doc(cfg(feature = "wasm")))]
pub mod wasm;

mod concurrent;
mod definition;
mod dynamic;
mod policy;
mod resources;
mod runtime;
#[cfg(test)]
#[path = "../tests/support/snapshot.rs"]
mod snapshot;

pub use aggregate::command::Command;
pub use aggregate::command::Handles;
pub use aggregate::cx::Cx;
pub use aggregate::envelope::Envelope;
pub use aggregate::instance::Aggregate;
pub use aggregate::reply::Replies;
pub use aggregate::rules::Invariant;
pub use block::name::Block;
pub use context::request::RequestContext;
pub use definition::DefinitionError;
pub use driver::in_memory::InMemory;
pub use message::exit::Defect;
pub use message::exit::Exit;
pub use message::redacted::Redacted;
pub use message::value::Message;
pub use model::builder::Model;
pub use policy::Policy;
pub use policy::Reacts;
pub use policy::Trigger;
pub use runtime::Effects;
#[cfg(feature = "derive")]
pub use story::literal::story;
pub use story::spec::Story;
pub use symbolic::int::Int;
pub use symbolic::str::Str;
pub use symbolic::value::Symbolic;
pub use time::timestamp::Timestamp;
pub use verify::builder::Verify;
pub use verify::builder::act;
pub use view::fold::Fold;
pub use view::fold::Folds;
pub use view::fold::View;

/// The README and the guides under `docs/` that hold Rust, compiled and run as doctests: each Rust
/// block in them is a test of this crate. `docs/proving-rules.md`, which proves rules, is the
/// prover's.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../docs/decisions.md")]
    struct Decisions;
    #[doc = include_str!("../docs/policies-sagas-external-systems.md")]
    struct PoliciesSagasExternalSystems;
    #[doc = include_str!("../docs/projections-and-streams.md")]
    struct ProjectionsAndStreams;
    #[doc = include_str!("../docs/queries.md")]
    struct Queries;
    #[doc = include_str!("../docs/rewrites-and-compactions.md")]
    struct RewritesAndCompactions;
    #[doc = include_str!("../docs/rules.md")]
    struct Rules;
    #[doc = include_str!("../docs/running-a-model-outside-a-story.md")]
    struct RunningAModelOutsideAStory;
    #[doc = include_str!("../docs/sealed-values-and-the-vault.md")]
    struct SealedValuesAndTheVault;
    #[doc = include_str!("../docs/stories.md")]
    struct Stories;
    #[doc = include_str!("../docs/systems-that-are-not-event-sourced.md")]
    struct SystemsThatAreNotEventSourced;
    #[doc = include_str!("../docs/telemetry.md")]
    struct Telemetry;
    #[doc = include_str!("../docs/views.md")]
    struct Views;
}
