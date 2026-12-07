//! What a domain crate and its stories and verifications use routinely:
//! `use alchemy_domain_test::prelude::*;`.
//!
//! The traits a model's blocks implement (with the derives of [`Message`]
//! and [`Symbolic`]), the values their handlers are handed, and what a test
//! starts from: [`Model`], [`Story`] (and [`#[story]`](macro@story)),
//! [`Verify`]; and for a system specified as a black box, event-sourced or
//! not: [`Spec`], and the [`Driver`] it runs
//! against ([`DriverBuilder`], [`HostDriver`]). Names generic enough to
//! clash with a domain's own (`Input`, `Entry`, `Page`, `Batch`, `Run`,
//! `Row`, `Report`, `Rule`) stay in their modules, as does everything a
//! story or a verification reads back (`StoryFailure`, `Report`).

pub use crate::aggregate::{Aggregate, Command, Cx, Envelope, Handles, Invariant, Ref, Transition};
pub use crate::decision::{Decision, DecisionStep, DecisionTransition, Slot};
pub use crate::driver::{Driver, DriverBuilder, HostDriver};
pub use crate::effects::Effects;
pub use crate::message::{Defect, Exit, Message, Never, Redacted, Variants};
pub use crate::model::Model;
pub use crate::policy::{Policy, PolicySources, Reacts, Trigger};
pub use crate::projection::{Projection, ProjectionSources, Projects, Stream};
pub use crate::query::{Answers, AnswersPages, Ask, Query, Waits};
pub use crate::rewrite::{Compaction, Rewrite};
pub use crate::saga::{Operation, Saga, SagaStatus, Signal};
pub use crate::spec::Spec;
#[cfg(feature = "derive")]
pub use crate::story::story;
pub use crate::story::{Story, any_order, in_order};
pub use crate::symbolic::{Int, Str, Symbolic};
pub use crate::time::Timestamp;
pub use crate::variants;
pub use crate::vault::Sealed;
pub use crate::verify::{Verify, act};
pub use crate::view::{Emitted, Fold, Folds, To, View, ViewSources};
