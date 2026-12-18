Up: [README.md](../README.md)

## Beyond upstream

Additions not present in `@alchemy.run/domain`:

- **Drivers (`App`, `AppDriver`, `WireApp`):** run black-box stories and verification against non-event-sourced
  services as well as `InMemory` models, including `holds` + `Probe` assertions. <!-- test: tests/verification/todo/specs.rs::the_todo_service_holds_every_story --> <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->
- **Validated client reads in stories:** `Story::read` / `Story::peek` run view and stream validators directly
  without an Api layer. <!-- test: tests/bank/reads.rs::a_view_is_a_security_boundary_owners_and_agents_read_it_others_are_rejected -->
- **`Verify::driver`:** async query invariants, panic detection, and differential `.conforms_to(&reference)`
  checking with shrunk `Story` counterexamples. <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: src/verify/tests/driver.rs::a_death_is_reported_with_the_shortest_sequence_to_it --> <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers --> <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk -->
- **Property testing, fuzzing, and Kani:** single-step checkers plus `proptest`, `bolero`, and `#[cfg(kani)]`
  integrations over plain Rust types ([Verifying Your App](verifying-your-app.md)).
- **`Story::holds_rule`:** appended to `Verify` counterexamples so pasted stories fail on the broken rule. <!-- test: tests/stories/rules.rs::an_aggregates_invariant_is_held_at_each_commit --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule -->
- **`ListedTwice` definition check:** rejects an aggregate listing the same command twice in `type Commands`. <!-- test: tests/verification/decisions/definition.rs::an_aggregate_lists_a_command_once -->
