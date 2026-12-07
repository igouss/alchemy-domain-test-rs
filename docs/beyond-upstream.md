Up: [README.md](../README.md)

## Beyond upstream

Upstream specifies and verifies event-sourced models only. This crate adds, with no counterpart there (see
"Systems that are not event-sourced"):

- `Driver`, `App` and `AppDriver` (module `driver`): any system a story runs on, an application driven
  through its own ports among them, and `InMemory`, the model run in memory.
- A `Story` of what a client does and sees (`BlackBox`), with its `holds` step and `Probe`: given/when/then
  over any driver, the model in memory and an app alike.
- `Verify::driver`: invariants read through queries, "the system never dies", and conformance to a reference
  driver (`conforms_to`, `probe`), each broken property reported with the shortest sequence found, as a story,
  a walk's shrunk first.
- `ModelBuilder::query_by` and `paged_query_by`: a model answering a query declared in another crate.

