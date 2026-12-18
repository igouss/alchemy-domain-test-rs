Up: [README.md](../README.md)

## Queries

A `Query` answers cross-key questions from a projection's store (single result via `Answers<Q>` or cursor-paged
via `AnswersPages<Q>`). <!-- test: tests/verification/todo/specs.rs::the_event_sourced_todo_list_holds_the_same_stories -->

- **Security boundary:** a query handler scopes results to the caller's `RequestContext`, which is checked at
  compile time in a `Story` and at runtime in a `Host`. <!-- test: tests/bank/queries.rs::a_handler_scopes_a_cross_key_result_to_what_the_caller_may_see --> <!-- test: tests/bank/queries.rs::a_query_asked_without_its_context_dies -->
- **Accounted outcomes:** unasserted rejections and handler defects fail the story. <!-- test: tests/bank/queries.rs::a_story_fails_on_a_query_rejection_no_step_asserts --> <!-- test: tests/bank/queries.rs::a_handler_that_dies_fails_the_story_with_its_defect -->
- **Read-your-writes:** views and projections run synchronously on commit in a story, so queries always see
  committed writes immediately (`waits` is validated against the model at build time). <!-- test: tests/bank/asks.rs::a_query_reads_the_view_and_stream_a_command_just_wrote_and_the_story_clock --> <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem -->

See `alchemy_domain_test::query` rustdoc and `examples/bank` for definitions and examples.
