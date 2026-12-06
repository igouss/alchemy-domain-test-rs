# Changelog

## Unreleased

- `Verify` is generic over what it verifies: `Verify::new(&story)` is a `Verify<OfModel>` (the default, so
  `Verify` alone still names it) and `Verify::driver(&driver)` a `Verify<OfDriver<'_, D>>`, which replaces
  `DriverVerify`. `commands`, `depth`, `budget`, `walks`, `seed`, `run_async`, `run` and `check` are one set of
  methods for both, and both run the same search: the same sequences, counts, seeds and reports as before.
  `OfModel` and `OfDriver` are exported from `verify`; `verify::Found` is unchanged.

- Licensed under Apache-2.0, with the license text in `LICENSE` (shipped in both published crates).
- Minimum supported Rust version: 1.90 for `alchemy-domain-test` and `alchemy-domain-derive`. The example
  bank domain and the prover's tests need 1.91 (`Duration::from_hours`).
- Crate metadata for crates.io and docs.rs: description, keywords, categories, an explicit package
  `include` list, and a versioned path dependency on `alchemy-domain-derive`. The examples, the prover and
  the wasm binding are not published.
- The `derive` feature can be turned off: the crate builds with `--no-default-features`.
- Every public type implements `Debug`.
- The public error types `Halt`, `Unanswered`, `Defect`, `Refused` and the prover's `Unsupported`
  implement `std::error::Error` (and `Display`: a `Halt` reads as the story's failure does).
- Telemetry: `Meter::record` observes a `u64` instead of an `f64` (every histogram counts whole
  milliseconds or inputs), and `Recorder::histogram`/`histograms` return `u64`. A lag is never negative.
- Telemetry: `SpanName::parse` reads a span name back from its `Display`; `Recorder::named` and
  `Recorder::one` look spans up by it.
- wasm binding: a number of milliseconds, a count or a time that is not a safe integer (past ±(2^53 − 1),
  where a JS number no longer holds every integer exactly) is an `INVALID` error ("… is out of range: …")
  instead of being clamped to the largest; an `Advance` by such a number is an invalid advance. An integer
  the binding would hand to JavaScript past that bound (a time past it: the clock, or a deadline) is an
  `INVALID` error ("9007199254740992 is out of range: a JS number holds every integer only up to
  ±9007199254740991") instead of a rounded number; a policy's reaction or a compaction's `archive` it would
  be handed to dies with that message instead.
- `Int` arithmetic that overflows or divides by zero panics with a message of its own, the same on a
  concrete value and in a proof's death: "Int addition overflowed", "Int subtraction overflowed", "Int
  multiplication overflowed", "Int division by zero", "Int division overflowed", "Int remainder by zero",
  "Int remainder overflowed" and "Int negation overflowed" (was std's "attempt to add with overflow" and
  the like, which a debug build of plain `i64` code prints too).
- A `Timestamp` plus or minus a `Duration` of more milliseconds than an `i64` holds panics with "a
  Timestamp plus {duration:?} overflows" (or "minus"), instead of "attempt to add with overflow".
- `UnscheduleError` is a struct: its `kind` (an `UnscheduleErrorKind`: `AlreadyExecuted`, `AlreadyCancelled` or
  `NotScheduled`), the `stream` and the `command_id`. `Unscheduled` is gone. It, `Due` and `ScheduleReceipt`
  are defined in `effects` (`host` re-exports them).
- `AnswersPages` extends `PagedQuery` and no longer declares its own `type Row`.
- `ProjectionHandler::rewriter(source)` answers a `Rewriter` for each source the run's handler follows, or `None`;
  it replaces `follows` and `rewrite`.
- Host errors carry the typed problem: `SendError`, `QueryError`, `ScheduleError` and `SagaError` have a
  `NotInModel` variant for a command, query or saga the model does not have (was a `Defect` with the same text),
  and `Host::start`/`status`/`signal`/`interrupt` and the host's by-name reads and saga methods fail with
  `NotInModel` instead of `Defect`.
- `ViewSources`, `PolicySources` and `ProjectionSources` live where they are defined, at `view::`,
  `policy::` and `projection::` (and in the prelude); `model::` no longer re-exports them.
- `dynamic::Key` names a block: `Key::command::<C>()`, `Key::query::<Q>()` or `Key::named(name)`, with
  `name()` and `is::<T>()`. It replaces `driver::CommandRef` and `driver::QueryRef`: a `Driver` is sent a
  command and asked a query by a `&Key`.
- The sealed traits `DynHost`, `DynHostBuilder`, `DynEffects` and `DynStory` are gone: their methods are
  inherent methods of `Host`, `HostBuilder`, `Effects` and `Story`, under the same names, so no import is
  needed. `Host::rewrite_on` and `Effects::rewrite_on` take the rewrite's input by reference.
- `SendError::map_rejected` maps a send error's rejection. `BuildError` implements `From<Fault>`.
- Documentation: the README's sections are files under `docs/` (one per section, listed in the README's
  "Guide"), and the published crate ships `docs/`. The prover's, the wasm binding's and the conformance
  rig's READMEs and `conformance/RESULTS.md` are split the same way, into `prove/docs/`, `wasm/docs/` and
  `conformance/docs/`.
