Up: [README.md](../README.md)

## Beyond upstream

Upstream specifies and verifies event-sourced models only. This crate adds, with no counterpart there (see
[Systems that are not event-sourced](systems-that-are-not-event-sourced.md)):

- Drivers: any system a story runs on, an application driven through its own ports (`App`, `AppDriver`) among
  them, and `InMemory`, the model run in memory.
- A story of what a client does and sees, which runs on any driver, the model in memory and an app alike, with its
  `holds` step and `Probe`. <!-- test: tests/verification/todo/specs.rs::the_todo_service_holds_every_story --> <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->
- A story's reads as a client, judged by the view's or the stream's validator. Upstream's story reads views and
  streams from inside the model only, unjudged; only a read through an Api is judged. <!-- test: tests/bank/reads.rs::a_view_is_a_security_boundary_owners_and_agents_read_it_others_are_rejected -->
- `Verify::driver`: invariants read through queries, "the system never dies", and conformance to a reference
  driver, each broken property reported with the shortest sequence found, as a story. <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: src/verify/tests/driver.rs::a_death_is_reported_with_the_shortest_sequence_to_it --> <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers --> <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk -->
- `Story::holds_rule`, which ends the story `Verify` prints: upstream's story holds no rule, so its counterexample,
  pasted, passes. <!-- test: tests/stories/rules.rs::an_aggregates_invariant_is_held_at_each_commit --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule -->
- A definition check of its own: an aggregate that lists a command twice in its `type Commands` is a problem
  (`ListedTwice`), where upstream's model takes it. <!-- test: tests/verification/decisions/definition.rs::an_aggregate_lists_a_command_once -->
