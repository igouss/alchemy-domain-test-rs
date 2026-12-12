//! What a domain crate and its stories and verifications use routinely:
//! `use alchemy_domain_test::prelude::*;`.
//!
//! The traits a model's blocks implement (with the derives of [`Message`],
//! [`Symbolic`], [`Block`] and of each block that only declares, as
//! [`View`]), the values their handlers are handed, and what a test
//! starts from: [`Model`], [`Story`] (and [`#[story]`](macro@story)), the
//! model in memory it runs on ([`InMemory`]), [`Verify`]. Names generic
//! enough to clash with a domain's own (`Input`, `Entry`, `Page`, `Batch`,
//! `Run`, `Row`, `Report`, `Rule`, `App`) stay in their modules, as does
//! everything a story or a verification reads back (`StoryFailure`,
//! `Report`) and what drives an application ([`driver`](crate::driver)).

pub use crate::aggregate::{Aggregate, Command, Cx, Envelope, Handles, Invariant, Ref, Transition};
pub use crate::block::Block;
pub use crate::context::{Carries, RequestContext};
pub use crate::decision::{Decision, DecisionStep, DecisionTransition, Slot};
pub use crate::driver::InMemory;
pub use crate::effects::Effects;
pub use crate::message::{Defect, Exit, Message, Never, Redacted, Variants};
pub use crate::model::Model;
pub use crate::policy::{Policy, PolicySources, Reacts, Trigger};
pub use crate::projection::{Projection, ProjectionSources, Projects};
pub use crate::query::{Answers, AnswersPages, Ask, Query, Waits};
pub use crate::rewrite::{Compaction, Compacts, Rewrite};
pub use crate::rule;
pub use crate::saga::{Executes, Operation, Saga, SagaStatus, Signal};
#[cfg(feature = "derive")]
pub use crate::story::story;
pub use crate::story::{Story, any_order, in_order};
pub use crate::stream::Stream;
pub use crate::symbolic::{Int, Str, Symbolic};
pub use crate::time::Timestamp;
pub use crate::variants;
pub use crate::vault::Sealed;
pub use crate::verify::{Verify, act};
pub use crate::view::{Emitted, Fold, Folds, To, View, ViewSources};
