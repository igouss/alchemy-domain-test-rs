//! A typed story's steps: a [`Story`](crate::Story) lowers each into its
//! [`DynStory`](super::DynStory)'s. A step
//! of what a client does and sees keeps the story's reach; one that looks
//! inside the model makes it [`WhiteBox`](super::WhiteBox).

mod calls;
mod commands;
mod environment;
mod holds;
mod outcome;
mod reads;
mod revisions;
mod sagas;

pub use commands::After;
pub(crate) use environment::Carrying;
pub(crate) use outcome::CheckFn;
pub use outcome::CheckOutcome;
pub use reads::{Asked, Peeked, Read};
