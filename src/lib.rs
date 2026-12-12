//! Given / when / then stories and rule verification for event-sourced domain
//! models: a Rust port of the testing framework of `@alchemy.run/domain`;
//! and executable specifications of any system, event-sourced or not.
//!
//! Declare a [`Model`](model::Model) from aggregates, views, policies,
//! projections, streams, queries, decisions, rewrites and sagas, then specify
//! its behaviour with a [`Story`](story::Story), run on the model in memory
//! ([`InMemory`](driver::InMemory)), and state what must always hold as
//! rules that [`Verify`](verify::Verify) searches for a way to break.
//!
//! A system that is not event-sourced (a CRUD service over SQL, a hexagonal
//! app, an HTTP API) is specified by the same stories, told of only what
//! its clients do and observe, run on a [`Driver`](driver::Driver) of it:
//! an [`App`](driver::App) behind its own ports, say. A story of what a
//! client sees runs on the model in memory and on the app alike, so one
//! story holds of both; one that looks inside the model runs only in memory,
//! and says so when it compiles. [`Verify::driver`](verify::Verify::driver)
//! searches a driver for the shortest sequence of commands that breaks an
//! invariant of it, or that it answers otherwise than a reference does.
//! Drivers and their verification are an extension: upstream has none of them.
//!
//! Each public item has one home, a module named for its concept:
//!
//! | Module | What it holds |
//! |---|---|
//! | [`block`] | what every block of a model is, named by its type: `Block` |
//! | [`aggregate`] | aggregates and the commands they decide: `Aggregate`, `Handles`, `Command`, `Cx`, `Envelope`, rules |
//! | [`context`] | what a command or a query is sent with, such as who sends it: `RequestContext`, `Context` |
//! | [`decision`] | commands decided against several instances at once: `Decision`, `Reads`, `Slot` |
//! | [`view`] | read models keyed by what they are about: `View`, `Folds`, `Emitted` |
//! | [`policy`] | "whenever this happens, do that": `Policy`, `Reacts`, `Trigger` |
//! | [`saga`] | processes with steps and waits, and external systems: `Saga`, `Run`, `Signal`, `Operation` |
//! | [`effects`] | what policies and sagas do: `Effects`, schedules, `all` / `join` / `race` |
//! | [`projection`] | projections, which consume events into a store they own: `Projection`, `Projects` |
//! | [`stream`] | keyed, append-only logs a projection writes and clients read: `Stream`, `Entry`, `StreamWrites` |
//! | [`query`] | questions answered from a projection's store: `Query`, `Answers`, `AnswersPages`, `PagedQuery` |
//! | [`read`] | who reads a view or a stream: `ValidatesView`, `ValidatesStream`, `UnguardedView`, `UnguardedStream`, `Validated`, `ReadRequest` |
//! | [`rewrite`] | rewrites and compactions of recorded events |
//! | [`model`] | the model and its declaration: `Model`, `ModelBuilder`, `World`, `Resources`, `Services`, definition errors |
//! | [`message`] | the values blocks exchange (`Message`, `Matches`, `Redacted`, `Never`), some variants of an event type (`Variants`, [`variants!`], and the `VariantTags` it checks them against), and how a handler ends (`Exit`, `Defect`) |
//! | [`vault`] | sealed values and the story's vault |
//! | [`time`] | `Timestamp` |
//! | [`story`] | given / when / then stories, on any driver: `Story`, `StoryFailure`, `Probe`; `#[story]` and the literals it writes (`IntLiteral`, `StrLiteral`, `FloatLiteral`) |
//! | [`driver`] | a system under test, which a story runs on: `Driver`, `InMemory`, `App`, `AppDriver` |
//! | [`host`] | a model run outside a story, driven by its embedder: `Host` |
//! | [`telemetry`] | the spans and metrics a story records: `Tracer`, `Meter`, `Recorder` |
//! | [`verify`] | rule verification: `Verify`, `act`, `Report`; a driver's: `Verify::driver`, `DriverReport` |
//! | [`verify::prover`] | the interface a prover implements for `Verify`: `Prover`, `Proof`, `Verdict` |
//! | [`symbolic`] | values a proof reasons about: `Int`, `Str`, `Symbolic`; [`symbolic::backend`] for a prover |
//! | [`dynamic`] | the erased layer the runtime works on, models defined at run time, and erased stories (`DynStory`) |
//! | `prove` | feature `prove`: the prover, `Prove`, a `Prover` that runs the domain's code symbolically with z3 |
//! | `wasm` | feature `wasm`: the JavaScript binding wasm/ builds; not for Rust callers |
//!
//! [`prelude`] re-exports what a domain crate and its stories and
//! verifications use routinely: `use alchemy_domain_test::prelude::*;`.
//! Everything else is imported from its module.
//!
//! The derives `#[derive(Message)]`, `#[derive(Symbolic)]`, `#[derive(Block)]`
//! and those of the blocks that only declare (`#[derive(Command)]`,
//! `#[derive(Query)]`, `#[derive(View)]`, `#[derive(Projection)]`,
//! `#[derive(Stream)]`, `#[derive(Policy)]`, `#[derive(Saga)]`,
//! `#[derive(Signal)]`; feature `derive`, on by default) live beside their
//! traits ([`message::Message`], [`block::Block`], ...): one `use` brings both. The attribute
//! [`#[story]`](macro@story::story) (feature `derive` too) lives beside the
//! literal traits it writes.

#![cfg_attr(docsrs, feature(doc_cfg))]

// The derives and `#[story]` name this crate `::alchemy_domain_test`, as a domain crate does.
extern crate self as alchemy_domain_test;

pub mod aggregate;
pub mod block;
pub mod context;
pub mod decision;
pub mod driver;
pub mod dynamic;
pub mod effects;
pub mod host;
pub mod message;
pub mod model;
pub mod policy;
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
mod resources;
mod runtime;
#[cfg(test)]
#[path = "../tests/support/snapshot.rs"]
mod snapshot;

/// The README and the guides under `docs/`, compiled and run as doctests: each Rust block in them
/// is a test of this crate. `docs/proving-rules.md`, which proves rules, is the `prove` module's.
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
    #[doc = include_str!("../docs/models-defined-at-run-time.md")]
    struct ModelsDefinedAtRunTime;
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
