//! What names a block of a model ([`Name`]), every block being named once, by its type, as
//! its [`Block`](crate::Block) says; and the streams of its instances.
//!
//! # Examples
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use bank_domain::Account;
//! use alchemy_domain_test::block::{Origin, StreamRef};
//!
//! let stream = StreamRef::aggregate(Account::NAME, "a-1");
//! assert_eq!(stream.to_string(), "Account/a-1");
//! assert!(matches!(stream.origin(), Origin::Aggregate(name) if name.as_str() == "Account"));
//! assert_eq!((stream.name(), stream.key()), ("Account", "a-1"));
//! ```

pub(crate) mod list;
pub(crate) mod name;
mod stream;

pub use name::Name;
pub use stream::{Origin, StreamRef};
