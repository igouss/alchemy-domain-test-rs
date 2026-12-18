Up: [README.md](../README.md)

## Running a model outside a story

`Host` (`alchemy_domain_test::host`) embeds a model directly in a server, REPL, or non-story test on the same
single-threaded runtime stories use.

- **Explicit settling:** `send` decides and commits; ready policies, saga steps, and due scheduled commands run in
  FIFO order only when `host.settle().await` is called. <!-- test: tests/platform/host/settling.rs::the_policies_that_are_ready_run_in_the_order_they_were_queued -->
- **Embedder-driven clock:** advancing the clock fires nothing until the next `settle()`; poll `next_wake()` to
  drive a real-time loop. <!-- test: tests/platform/host/schedules.rs::a_timer_fires_once_the_clock_reaches_it_and_not_before -->
- **Runtime context checks:** unlike a `Story`, a `Host` overlays `Caller` contexts dynamically, so a missing
  `RequestContext` fails at runtime as a defect. <!-- test: tests/platform/host/commands.rs::a_command_sent_without_its_context_dies -->
- **Adapters required:** there are no story stubs; every external operation called must have an adapter. <!-- test: tests/platform/host/control.rs::a_call_to_an_operation_the_host_has_no_adapter_for_dies -->
- **Introspection:** failed policies/projections, dead sagas, and ordered commits can be read back from the host. <!-- test: tests/platform/host/control.rs::every_commit_is_read_in_order -->

See `alchemy_domain_test::host` rustdoc for usage examples and [wasm/README.md](../wasm/README.md) for the JS
`createHost` binding.
