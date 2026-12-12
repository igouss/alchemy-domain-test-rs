Up: [README.md](../README.md)

## Beyond upstream

Upstream specifies and verifies event-sourced models only. This crate adds, with no counterpart there (see
"Systems that are not event-sourced"):

- `Driver`, `App` and `AppDriver` (module `driver`): any system a story runs on, an application driven
  through its own ports among them, and `InMemory`, the model run in memory.
- A `Story` of what a client does and sees (`BlackBox`), with its `holds` step and `Probe`: commands sent,
  their replies and rejections, queries and checks, over any driver, the model in memory and an app alike. <!-- test: tests/verification/todo/specs.rs::the_todo_service_holds_every_story --> <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories --> <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story -->
- A story's reads as a client, judged by the view's or the stream's validator: `read` / `read_none` /
  `read_rejected` and `peek` / `peek_none` / `peek_rejected`. <!-- test: tests/bank/reads.rs::a_view_is_a_security_boundary_owners_and_agents_read_it_others_are_rejected --> <!-- test: tests/bank/reads.rs::only_the_owner_or_an_agent_peeks_at_an_accounts_card --> <!-- test: tests/bank/reads.rs::a_key_no_event_reached_is_read_as_nothing --> Upstream's story reads views and streams from
  inside the model only, unjudged: `view` gets a key's state, `emitted` and `streamed` list its events and
  entries; only a read through an Api is judged.
- `Verify::driver`: invariants read through queries, "the system never dies", and conformance to a reference
  driver (`conforms_to`, `probe`), each broken property reported with the shortest sequence found, as a story,
  a walk's shrunk first. <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: src/verify/tests/driver.rs::a_death_is_reported_with_the_shortest_sequence_to_it --> <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers --> <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk -->
- A definition check of its own: an aggregate that lists a command twice in its `type Commands` is a problem
  (`ListedTwice`: `Twins lists Deposit twice`). <!-- test: tests/verification/decisions/definition.rs::an_aggregate_lists_a_command_once --> Upstream's model takes it, as the aggregate it already names.

