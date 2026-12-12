//! A small bank: the example domain of `alchemy-domain-test`, the model its
//! tests tell stories about and its prover proves. It is laid out by the
//! conventions in docs/conventions.md: one block per file, one folder per
//! subdomain, the model, the request context and the rejection reads share
//! at the crate root.

/// Accounts: the aggregate that holds a customer's money, its commands and rewrites, and the
/// views and streams of its balance.
pub mod account;
/// Customers: registration under a unique username, sealed contact details, erasure, and each
/// customer's dashboard.
pub mod customer;
/// Fraud review: each account's money out per day, scored by an external system, freezing an
/// account that looks risky.
pub mod fraud;
/// The ledger: every money movement in a table outside the model, and the queries that read it.
pub mod ledger;
/// Risk: views of large deposits and withdrawals, and views over those views.
pub mod risk;
/// Settlements: money a payment processor settles, refunded when the account is no longer open.
pub mod settlement;
/// Statements: asked for, sent the next day by a scheduled command, unless cancelled first.
pub mod statement;
/// Transfers between accounts: the aggregate, the saga that moves the money, its approval
/// deadline, and the views of where each transfer is.
pub mod transfer;

mod bank_model;
mod current_actor_context;
mod forbidden_rejection;
mod money;

pub use account::*;
pub use bank_model::*;
pub use current_actor_context::*;
pub use customer::*;
pub use forbidden_rejection::*;
pub use fraud::*;
pub use ledger::*;
pub use money::*;
pub use risk::*;
pub use settlement::*;
pub use statement::*;
pub use transfer::*;
