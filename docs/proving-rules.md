Up: [README.md](../README.md)

## Verifying rules with property tests, fuzzers, and Kani

For copy-pasteable end-to-end recipes (event-sourced `bank`-style and SQL/HTTP `todo`-style), see
[Verifying Your App](verifying-your-app.md).

`Verify` checks the command sequences you give it (and random walks over them). To cover a wider
input space — or formally prove an aggregate's invariants and transitions over every state and
command — `alchemy-domain-test` provides three layered building blocks over plain Rust types
(`i64`, `u32`, `String`, `Timestamp`, `Redacted<T>`, `Sealed<T>`):

1. **Zero-dependency single-step checkers** (`alchemy_domain_test::verify`):
   - `check_invariants::<A>(&state)` validates every invariant in `A::invariants()`.
   - `check_aggregate_step::<A, C>(&state, &cmd, &cx)` runs `decide`, checks for unsealed `Sealed`
     values, folds `evolve`, and checks every invariant and transition, returning a `StepViolation`
     with a `Story`-style counterexample snippet (`violation.story()`).
   - `check_aggregate_step_catching::<A, C>(&state, &cmd, &cx)` also catches panics and arithmetic
     overflows as `StepViolation` (`violation.is_panic() == true`, `RuleKind::NeverDies`).
2. **Reusable single-trace execution** (`Verify::run_trace`, `Verify::check_trace`):
   - Runs one generated `Vec<Action>` against either an event-sourced `InMemory` model
     (`Verify::new`) or a non-event-sourced service behind a `Driver` (`Verify::driver`), reusing
     the same `Verify` setup across thousands of generated traces.
3. **Optional verifier integrations** (zero cost unless enabled):
   - `feature = "proptest"` (`alchemy_domain_test::verify::proptest`):
     - `Arbitrary` for `Timestamp`, `Redacted<T>`, `Sealed<T>`.
     - `Verify::proptest()` (`ProptestRunner`) with `.cases(n)`, `.check(strategy)`, `.run(strategy)`,
       and `.check_with(strategy, executor)` / `.run_with(strategy, executor)` for async drivers.
     - `TraceModel` + `stateful_traces` for model-guided trace generation.
     - `check_aggregate`, `check_aggregate_with_context`, `check_all_commands`,
       `check_all_commands_arbitrary`, `check_decision`, `check_rewrite`, and `check_compaction`
       (plus `run_*` equivalents returning `Result`).
   - `feature = "bolero"` (`alchemy_domain_test::verify::bolero`):
     - `TypeGenerator` for `Timestamp`, `Redacted<T>`, `Sealed<T>`.
     - `Verify::bolero()` (`TraceRunner`) for driving `bolero::check!()` over traces (sync or async).
     - `TraceModel` + `stateful_traces` for model-guided fuzzing.
     - `check_aggregate`, `check_aggregate_with_context`, `check_decision`, `check_rewrite`,
       `check_compaction`, `all_commands`, and `all_commands_with` that run fast in `cargo test`,
       fuzz with `cargo bolero test --engine libfuzzer`, or formally verify with
       `cargo bolero test --engine kani`.
   - `#[cfg(kani)]` (`alchemy_domain_test::verify::kani`):
     - Zero-dependency Kani module compiled only under `cargo kani`.
     - `kani::Arbitrary` for `Timestamp`, `Redacted<T>`, `Sealed<T>`.
     - `prove_step` and `prove_all_commands::<A>()` for exhaustive formal verification of every
       command in `A::Commands`, including native panic and arithmetic-overflow checking.

### Locks

`Verify::lock(file)` keeps each rule's text in a lock file so a rule cannot be removed or silently
altered without showing in code review. Under `CI`, nothing is written and new rules fail until
locked; `UPDATE_VERIFY_LOCK=1` updates changed rules and reports which ones were relocked.
