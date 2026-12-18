Up: [README.md](../README.md)

## Systems that are not event-sourced

A system that is not event-sourced (a CRUD service over SQL, a hexagonal app, an HTTP API) is specified and
verified through what its clients do and observe: its `Command`s, their replies and rejections, and its `Query`s,
driven through `App` + `AppDriver` (or `WireApp` over JSON with `feature = "wire"`). See `examples/todo` for a
complete working implementation.

### Isolation and black-box stories

`App::start` builds a fresh, isolated instance per run (e.g. a fresh schema or in-memory store), and `App::stop`
tears it down after every passing or failing run — because a story may run multiple conflicting orders and `Verify`
runs many traces. <!-- test: tests/stories/specs/drivers.rs::each_run_starts_a_fresh_session --> <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->

A black-box story (commands, replies, queries, clock, `holds`) runs on both `AppDriver` and `InMemory`. Any step
that inspects model internals (`given`, `then`, `view`, `call`, `saga`) fails to compile against `AppDriver`.
Cross-query assertions use `holds(name, check)` over an async `Probe`. <!-- test: tests/stories/specs/both.rs::the_crud_bank_holds_every_story -->

### Verifying a driver

`Verify::driver(&driver)` checks async invariants (over `Probe<'_, AsProvided>`) and "the system never dies".
`.conforms_to(&reference)` sends every command to a reference driver too and fails on the first reply, rejection,
or `.probe(Query, input)` answer that diverges: <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: src/verify/tests/driver.rs::a_reply_the_reference_does_not_give_is_a_divergence -->

- Each breach prints the shortest sequence found as a pasteable `Story`; a conformance divergence asserts what the
  reference answered so the pasted story passes on the reference and fails on the system. <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers -->
- Counterexamples end with `.holds_as_provided(..)`, matching `Probe<'_, AsProvided>`, and sequences found by
  random walks are shrunk before reporting. <!-- test: tests/stories/specs/both.rs::a_checks_probe_asks_with_what_the_run_provided --> <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk -->

For property-based differential testing over real async runtimes, see [Verifying Your App](verifying-your-app.md).
