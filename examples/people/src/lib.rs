//! The bank's customers: their contact details, sealed under each
//! customer's key, the query that opens them, and the saga that forgets a
//! customer. A second model of the example domain of
//! `alchemy-domain-test`, so a crate of its own, laid out as the bank is.

/// Customers' contact details, sealed under each customer's key: the aggregate, its command,
/// the query that opens them, and the saga that forgets a customer.
pub mod customer;

mod current_actor_context;
mod people_model;

pub use current_actor_context::*;
pub use customer::*;
pub use people_model::*;
