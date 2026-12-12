//! A small bank: the example domain of `alchemy-domain-test`, the model its
//! tests tell stories about and its prover proves. It is laid out by the
//! conventions in docs/conventions.md: one block per file, one folder per
//! subdomain, the model, the request context and the rejection reads share
//! at the crate root.

pub mod account;
pub mod customer;
pub mod fraud;
pub mod ledger;
pub mod risk;
pub mod settlement;
pub mod statement;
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
