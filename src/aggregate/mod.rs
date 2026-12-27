//! Aggregates and the commands they decide. An [`Aggregate`](crate::Aggregate) is a thing
//! whose rules must hold in one transaction: it decides each [`Command`](crate::Command)
//! it lists ([`Handles`](crate::Handles)) against its state, and its state is the fold of
//! the events it recorded ([`Envelope`](crate::Envelope) says where and when each was).
//! Its rules are [`Invariant`](crate::Invariant)s and [`Transition`]s, a transition over the
//! [`Step`] a command took.

#[cfg(feature = "wasm")]
mod binding;
pub(crate) mod command;
pub(crate) mod cx;
pub(crate) mod envelope;
pub(crate) mod instance;
pub(crate) mod list;
pub(crate) mod reply;
pub(crate) mod rules;

pub use command::{CommandIdReused, Commit, Receipt, Refused};
pub(crate) use command::{SchedulableCommand, command_specs, receipt, typed_receipt};
pub(crate) use envelope::EnvelopeBuf;
pub use instance::Ref;
pub(crate) use instance::{aggregate_spec, state_of};
pub(crate) use list::CommandList;
pub(crate) use reply::RepliedCommand;
pub use reply::{NoReply, Replied};
pub(crate) use rules::Taken;
pub use rules::{Step, Transition};
