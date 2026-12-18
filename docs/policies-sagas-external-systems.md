Up: [README.md](../README.md)

## Policies, sagas, external systems

### Policies

A `Policy` reacts to events through `Effects` (sending commands, calling external systems, starting sagas,
scheduling commands). It is built fresh per run from its factory so no state leaks across story interleavings,
and processes triggers sequentially per key. <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it --> <!-- test: tests/runs/keyed_policies/one_source.rs::triggers_for_one_key_run_in_order_whatever_instance_they_come_from -->

### Sagas

A `Saga` declaration is separated from its `Executes<S>` implementation (registered via a per-run factory). A
saga run outlives whatever started it, so it inherits no `RequestContext` — commands that require one must pass
it explicitly via `cx.with(..)`. <!-- test: tests/runs/provided_services.rs::a_saga_run_is_given_nothing_the_story_that_starts_it_carries --> <!-- test: tests/runs/provided_services.rs::a_saga_run_gives_the_request_context_its_command_declares_itself -->

Compensations registered via `cx.compensate(..)` run LIFO whenever a saga rejects, dies, or is interrupted, and
all remaining compensations still run if one dies. <!-- test: tests/runs/saga_compensations/mod.rs::an_interrupted_run_undoes_its_steps_last_first_and_ends_interrupted --> <!-- test: tests/runs/saga_compensations/mod.rs::a_compensation_that_dies_does_not_stop_the_ones_registered_before_it -->
An interrupted saga cancels at its current `.await` and ends `Interrupted` (not a death, so a story need not
assert it). <!-- test: tests/runs/saga_interrupts.rs::an_interrupted_run_stops_where_it_waits_and_the_story_need_not_assert_it -->

### External systems and defects

External calls are either stubbed and answered step-by-step in a story (`.call(..)` + `.succeed`/`.fail`/`.die`)
or backed by a real adapter (`InMemory::adapter`, asserted with `.returned`/`.failed`/`.died`). A call that dies
kills the policy or saga run that made it. <!-- test: tests/stories/orders/calls.rs::a_real_call_that_dies_kills_its_run_and_is_asserted -->

See `examples/bank`, `alchemy_domain_test::saga`, and `alchemy_domain_test::effects` rustdoc for code examples.
