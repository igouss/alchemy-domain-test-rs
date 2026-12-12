Up: [README.md](../README.md)

## Beyond upstream

Upstream specifies and verifies event-sourced models only. This crate adds, with no counterpart there (see
"Systems that are not event-sourced"):

- `Driver`, `App` and `AppDriver` (module `driver`): any system a story runs on, an application driven
  through its own ports among them, and `InMemory`, the model run in memory.
- A `Story` of what a client does and sees (`BlackBox`), with its `holds` step and `Probe`: given/when/then
  over any driver, the model in memory and an app alike.
- A story's reads as a client, judged by the view's or the stream's validator: `read` / `read_none` /
  `read_rejected` and `peek` / `peek_none` / `peek_rejected`. Upstream's story reads views and streams from
  inside the model only, unjudged: `view` gets a key's state, `emitted` and `streamed` list its events and
  entries; only a read through an Api is judged.
- `Verify::driver`: invariants read through queries, "the system never dies", and conformance to a reference
  driver (`conforms_to`, `probe`), each broken property reported with the shortest sequence found, as a story,
  a walk's shrunk first.
- A definition check of its own: an aggregate that lists a command twice in its `type Commands` is a problem
  (`ListedTwice`: `Twins lists Deposit twice`). <!-- test: tests/verification/decisions/definition.rs::an_aggregate_lists_a_command_once --> Upstream's model takes it, as the aggregate it already names.

