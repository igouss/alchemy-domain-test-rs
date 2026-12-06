Up: [README.md](../README.md)

## Beyond upstream

Upstream specifies and verifies event-sourced models only. This crate adds, with no counterpart there (see
"Systems that are not event-sourced"):

- `Driver`, `DriverBuilder` and `HostDriver` (module `driver`): any system behind a black-box boundary, a model
  run on a host among them.
- `Spec` and `DynSpec` (module `spec`), with its `holds` step and `Probe`: given/when/then over a driver.
- `Verify::driver`: invariants read through queries, "the system never dies", and conformance to a reference
  driver (`conforms_to`, `probe`), each broken property reported with the shortest sequence found, as a spec,
  a walk's shrunk first.
- `ModelBuilder::query_by` and `paged_query_by`: a model answering a query declared in another crate.

