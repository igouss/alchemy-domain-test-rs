//! Given / when / then stories and rule verification for event-sourced domain
//! models: a Rust port of the testing framework of `@alchemy.run/domain`;
//! and executable specifications of any system, event-sourced or not.
//!
//! Declare a [`Model`] from aggregates, views, policies, projections,
//! streams, queries, decisions, rewrites and sagas, then specify its
//! behaviour with a [`Story`], run on the model in memory ([`InMemory`]),
//! and state what must always hold as rules that [`Verify`] searches for a
//! way to break.
//!
//! A system that is not event-sourced (a CRUD service over SQL, a hexagonal
//! app, an HTTP API) is specified by the same stories, told of only what
//! its clients do and observe, run on a [`Driver`](driver::Driver) of it:
//! an [`App`](driver::App) behind its own ports, say. A story of what a
//! client sees runs on the model in memory and on the app alike, so one
//! story holds of both; one that looks inside the model runs only in memory,
//! and says so when it compiles. [`Verify::driver`] searches a driver for
//! the shortest sequence of commands that breaks an invariant of it, or that
//! it answers otherwise than a reference does. Drivers and their
//! verification are an extension: upstream has none of them.
//!
//! The crate's root is the vocabulary every domain crate and its stories
//! use: glob the [`prelude`], which holds it and none of the modules, or
//! name items from the root and the modules. The values blocks exchange
//! ([`Message`], [`Redacted`], [`Int`], [`Str`], [`Timestamp`],
//! [`Symbolic`]); aggregates and their commands
//! ([`Block`], [`Aggregate`], [`Command`], [`Handles`], [`Cx`],
//! [`Envelope`], [`Invariant`], [`rule!`]); views ([`View`], [`Folds`],
//! [`Fold`]); policies ([`Policy`], [`Reacts`], [`Trigger`], [`Effects`]);
//! how a handler ends ([`Exit`], [`Defect`]); request contexts
//! ([`RequestContext`]); the model ([`Model`], [`DefinitionError`]); some
//! variants of an event type ([`variants!`]); and what a test starts from
//! ([`Story`], [`#[story]`](macro@story), [`InMemory`], [`Verify`], [`act`]).
//!
//! Everything else has one home, a module named for its concept, and is
//! imported from it:
//!
//! | Module | What it holds |
//! |---|---|
//! | [`prelude`] | the root's items, to glob: `use alchemy_domain_test::prelude::*;` |
//! | [`block`] | what names a block: `Name`, and the streams of its instances |
//! | [`aggregate`] | an instance, `Ref`; the rules over a command's `Step`, `Transition`; what a send returns: `Receipt`, `Refused` |
//! | [`context`] | what carries request contexts, `Carrier`, `Carries`; and `Context`, what a command declares |
//! | [`decision`] | commands decided against several instances at once: `Decision`, `Slot` |
//! | [`view`] | a view's emitted events as a source, `Emitted`; the keys an event goes to, `To` |
//! | [`saga`] | processes with steps and waits, and external systems: `Saga`, `Run`, `Signal`, `Operation` |
//! | [`effects`] | schedules, `Due`; `all` / `join` / `race` |
//! | [`projection`] | projections, which consume events into a store they own: `Projection`, `Projects` |
//! | [`stream`] | keyed, append-only logs a projection writes and clients read: `Stream`, `Entry`, `StreamWrites` |
//! | [`query`] | questions answered from a projection's store: `Query`, `Answers`, `AnswersPages`, `Page` |
//! | [`read`] | who reads a view or a stream: `Validates`, `ReadRequest` |
//! | [`rewrite`] | rewrites and compactions of recorded events |
//! | [`model`] | the model's declaration: `ModelBuilder`, `World`, `Instance`, `Resources`, `Services`, definition problems |
//! | [`message`] | what a step expects of a value, `Matches`; some variants of an event type, `Variants` |
//! | [`vault`] | sealed values and the story's vault |
//! | [`time`] | where a story moves its clock: `ClockAt` |
//! | [`story`](mod@story) | given / when / then stories, on any driver: `StoryFailure`, `Probe`, `any_order`, `in_order`; the `Literal`s `#[story]` writes |
//! | [`driver`] | a system under test, which a story runs on: `Driver`, `App`, `AppDriver` |
//! | [`host`] | a model run outside a story, driven by its embedder: `Host` |
//! | [`telemetry`] | the spans and metrics a story records: `Tracer`, `Meter`, `Recorder` |
//! | [`verify`] | what a verification reports: `Report`, `Action` |
//! | `prove` | feature `prove`: the prover, `Prove`, which runs the domain's code symbolically with z3, and its proofs as a report shows them: `Proof`, `Verdict` |
//! | [`symbolic`] | how a hand-written `Symbolic` picks a shape and keeps a value in range: `choose`, `assume` |
//! | `wasm` | feature `wasm`: the JavaScript binding wasm/ builds; not for Rust callers |
//!
//! The derives (feature `derive`, on by default) share their trait's name
//! and path: `#[derive(Message)]`, `#[derive(Symbolic)]`, `#[derive(Block)]`,
//! `#[derive(Command)]`, `#[derive(View)]` and `#[derive(Policy)]` at the
//! root; `#[derive(Query)]`, `#[derive(Projection)]`, `#[derive(Stream)]`,
//! `#[derive(Saga)]` and `#[derive(Signal)]` in their modules. One `use`
//! brings both.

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

/// The README and the guides under `docs/`, compiled and run as doctests: each Rust block in them
/// is a test of this crate. `docs/proving-rules.md` and `docs/the-prover.md`, which prove rules, are the
/// prover's.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../docs/beyond-upstream.md")]
    struct BeyondUpstream;
    #[doc = include_str!("../docs/conventions.md")]
    struct Conventions;
    #[doc = include_str!("../docs/decisions.md")]
    struct Decisions;
    #[doc = include_str!("../docs/differences-from-upstream.md")]
    struct DifferencesFromUpstream;
    #[doc = include_str!("../docs/not-ported-not-applicable.md")]
    struct NotPortedNotApplicable;
    #[doc = include_str!("../docs/not-ported-planned.md")]
    struct NotPortedPlanned;
    #[doc = include_str!("../docs/not-ported-rust-idioms.md")]
    struct NotPortedRustIdioms;
    #[doc = include_str!("../docs/notes.md")]
    struct Notes;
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
    #[doc = include_str!("../docs/spans-the-runtime-does-not-open.md")]
    struct SpansTheRuntimeDoesNotOpen;
    #[doc = include_str!("../docs/stories.md")]
    struct Stories;
    #[doc = include_str!("../docs/story-steps-orders-and-reports.md")]
    struct StoryStepsOrdersAndReports;
    #[doc = include_str!("../docs/systems-that-are-not-event-sourced.md")]
    struct SystemsThatAreNotEventSourced;
    #[doc = include_str!("../docs/telemetry.md")]
    struct Telemetry;
    #[doc = include_str!("../docs/verifying-a-driver.md")]
    struct VerifyingADriver;
    #[doc = include_str!("../docs/views.md")]
    struct Views;
    #[doc = include_str!("../docs/what-is-not-ported.md")]
    struct WhatIsNotPorted;
}
