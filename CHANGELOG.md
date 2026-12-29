# Changelog

## 0.1.0 - 2026-12-29

The first release, 0.1.0. `alchemy-domain-test` ports the testing framework of
[`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`) to Rust, with the domain kernel a
story needs to run a model in memory; `alchemy-domain-derive` holds its macros.

### API

- The crate's root and `prelude` hold the vocabulary a domain and its tests write; everything else has one home, a module named for its concept.
- Every failure is a type that says where it comes from, and what a host, a call or a story fails with is `Send + Sync` when its outputs and rejections are.
- An enum a planned step can grow, and a struct a user only reads, are `#[non_exhaustive]`; the rest are closed on purpose (`xtask/public-api/growth.toml` says why).

### The domain kernel

- Aggregates with invariants and transitions, and decisions across instances.
- A command with no reply needs nothing written for it; one with a reply has it given in `Replies` (an aggregate's) or `DecisionReplies` (a decision's).
- Views, projections, streams, and queries answered in one result or in pages.
- A projection handed its inputs a batch of one key at a time (`Batches`, `projection_in_batches`), each run of one kind flushed once.
- Policies, and sagas with compensations, signals, interrupts and schedules.
- External operations, which a story stubs or answers.
- Commands sent again under their id answer their first receipt.
- Rewrites and compactions of recorded events.
- Sealed values and a vault whose shredded key leaves every copy unreadable.
- Request contexts, which `decide` and every handler read typed.
- `build` returns every definition problem at once, in a `DefinitionError`.

### Declarations

- Derives for `Message`, `Symbolic` and each block's trait, which refuse a wrong attribute at its token.
- `#[story]` writes a literal as the type its place declares.
- `#[message(transparent)]` writes a struct with one field as that field, so a newtype prints as the value it wraps, which `#[story]` reads back.
- A type used as a `Message` (a request context, a field) that is not one is refused in words: derive it, and keep what is not data in a `Carrier`.

### Stories

- `Story`: given, when and then steps, run on a driver, that fail with the story printed and each step marked.
- On `InMemory` a story runs every order of concurrent work that can matter.
- A story carries its request context and its reach (`BlackBox`, `WhiteBox`) in its type.
- A story prints as code that pastes back and runs, each value as the code that builds it (`AccountEvent::Withdrew { amount: 30 }`, `Message::fmt_code`), so no variant is imported; a request context is a `Message`.

### Verification

- `Verify` holds a model or a driver to its rules over every short sequence of commands, then seeded walks.
- A broken rule is reported with the shortest sequence found, as a story; `Report::breaches` iterates them.
- `Story::holds_rule` holds a rule of the model as `Verify` does; the story `Verify` prints of a broken rule ends with it, so pasted it fails on that rule.
- `rule!` keeps each rule's text, and a lock file fails a rule that changes or says less.
- `Verify` runs each sequence with upstream's faults, each on unless turned off: `redeliver` delivers again a policy's delivery that called an external system or had a command refused, under the same command ids (`Report::repeated` lists each call made again), and `reorder` also runs each reaction behind the others that wait; `Report::faults` says which ran.

### The prover (feature `prove`)

- `prove::Prove` proves an aggregate's invariants and transitions for every input, running its code symbolically with z3.
- `Verify` takes a proof for the model's aggregate of its type, which lists the same commands; one of another type that bears its name fails the verification.

### Reads

- A view or a stream that declares a context or a rejection judges each client's read through its validator.

### Drivers and hosts

- `InMemory` runs a model; `driver::App` and `AppDriver` run an application that is not event-sourced.
- `host::Host` runs a model outside a story.
- Telemetry records the spans and metrics upstream records, with an in-memory `Recorder` to assert on.

### The JavaScript binding (feature `wasm`)

- It defines models at run time, to run upstream's own tests against this runtime ([conformance/README.md](conformance/README.md)).
- A projection's `project` and `rewrite` are handed a batch of one key's inputs in one call, as many as its run's `batch` says.

### Examples

- `bank_domain`, `people_domain` and `todo_service`, the domains the tests and guides use.

### Packaging

- Apache-2.0. MSRV 1.95. Features: `derive` (on by default), `prove` and `wasm`.
- Every public item but those `[examples.unshown]` of `xtask/expected.toml` lists, with why, has an example run as a doctest; `docs/` holds the guides.
- `cargo xtask gates` runs every check a change is held to ([CONTRIBUTING.md](CONTRIBUTING.md)); a check that fails keeps its logs under `target/xtask/logs/failed/`, and the README's example and the numbers the guides repeat are held to what they copy.

### Differences from upstream

See [docs/what-is-not-ported.md](docs/what-is-not-ported.md) and [docs/beyond-upstream.md](docs/beyond-upstream.md).
