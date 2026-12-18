Up: [README.md](../README.md)

## Stories

A `Story` runs given/when/then steps against the real model in memory (policies, sagas, views, and projections all
execute). It fails on any event, rejection, external call, or saga death that no step accounts for, so a passing
story accounts for every outcome. <!-- test: tests/stories/story/reports.rs::fails_on_a_committed_event_no_step_asserts --> <!-- test: tests/stories/story/steps.rs::fails_on_an_unasserted_rejection --> <!-- test: tests/stories/story/calls.rs::fails_on_an_unanswered_external_system_call --> <!-- test: tests/stories/orders/defects.rs::a_saga_that_dies_must_be_asserted -->

See `examples/bank` and `Story` rustdoc for step examples.

### Type-level guarantees

- A story's type tracks the active `RequestContext`, so sending a command or asking a query without providing its
  declared context is a compile error. <!-- test: src/story/typed/environment.rs - story::typed::environment::Story<R,L,X>::provide (compile fail) -->
- A black-box story (commands, replies, queries, clock, `holds`) runs on any `Driver`; adding a white-box step
  (`given`, `then`, `view`, `call`, `saga`, etc.) restricts it at compile time to `InMemory`. See
  [Systems that are not event-sourced](systems-that-are-not-event-sourced.md).

### Literals: `#[story]`

`#[story]` rewrites bare literals in struct fields and constructor arguments into their target types (e.g. `"sam"`
into `String`, `"2026-01-02T09:00:00Z"` into `Timestamp`). Out-of-range numbers fail to compile; invalid timestamps
panic at runtime naming the literal and line. <!-- test: src/time/timestamp.rs::tests::a_literal_that_is_not_a_time_panics_naming_it --> <!-- test: tests/stories/literals/rules.rs::fields_nested_values_variants_and_constructors -->

### Conflicting concurrent orders

When multiple ready units of concurrent work (policies, saga steps, due scheduled commands) **conflict** — one
writes what another reads or writes — the story runs once per conflicting order, and every order must pass.
Non-conflicting units commute and run in one order. <!-- test: tests/stories/orders/ordering.rs::a_story_runs_each_order_of_two_writers_to_one_stream --> <!-- test: tests/runs/conflicts.rs::units_that_only_read_the_same_stream_commute --> <!-- test: tests/runs/conflicts.rs::a_command_refused_in_one_order_is_accepted_in_another -->
A failure in an alternate order reports which unit ran before which. <!-- test: tests/stories/orders/ordering.rs::an_outcome_that_depends_on_the_order_fails_in_the_order_that_changes_it -->

### Failure output and pasteable stories

A failed story prints every step and the events committed so far; `Redacted` fields print `<redacted>` while still
comparing by value. <!-- test: tests/stories/story/reports.rs::a_failed_then_reports_every_step_and_the_events_so_far --> <!-- test: tests/stories/failures/reports.rs::a_report_never_prints_a_redacted_value -->

Printed counterexamples from `Verify`, `StepViolation`, and `Story::to_string()` are valid Rust story code that
pastes directly into a `#[test] #[story]` with `.check_on(&driver)` added. <!-- test: tests/stories/specs/reports.rs::a_story_written_back_pastes_and_fails_the_same_way --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule -->
A `Verify` rule breach ends with `.holds_rule(owner, rule)`, which holds that rule at every step up to that point
so the pasted story fails on the same breach (unless it required a fault or alternate reaction order). <!-- test: tests/stories/rules.rs::a_rule_broken_on_the_way_fails_though_the_end_keeps_it --> <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/verification/upstream/faults.rs::two_reactions_to_one_event_run_in_either_order -->
