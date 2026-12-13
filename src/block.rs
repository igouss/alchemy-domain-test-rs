//! What names a block of a model ([`Name`]), every block being named once, by its type, as
//! its [`Block`](crate::Block) says; and the streams of its instances.

pub(crate) mod list;
pub(crate) mod name;
mod stream;

pub use name::Name;
pub use stream::{Origin, StreamRef};
