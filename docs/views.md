Up: [README.md](../README.md)

## Views

A `View` folds events into state per key and may emit events of its own for other views and policies. Views can
layer over other views' emitted events (`Emitted<V>`); cycles are rejected with `DefinitionError`. <!-- test: tests/bank/views.rs::views_must_fold_views_of_the_model_and_no_cycle -->

History (`given`) reaches views and downstream views, but never policies — history has already happened, so
reacting to it would act twice. <!-- test: tests/stories/story/steps.rs::history_reaches_views_but_never_policies -->

### Security boundary

A guarded view declares its `context` and `rejection` and requires a `Validates` impl at compile time. <!-- test: src/model/builder.rs - model::builder::ModelBuilder::view (compile fail) --> <!-- test: tests/bank/reads.rs::a_view_is_a_security_boundary_owners_and_agents_read_it_others_are_rejected -->
Only client reads (`Story::read`, `Host::view_as`) are validated; internal model reads (`Effects::view`, `World`,
`Story::view`, `Story::emitted`) are not. Streams validate client reads the same way. <!-- test: tests/platform/host/reads.rs::a_read_from_inside_the_model_is_not_judged -->

See `alchemy_domain_test::view` rustdoc and `examples/bank` for definitions and examples.
