Up: [README.md](../README.md)

## Verifying a driver

- **Verifying a driver.** `Verify::driver(&driver)` runs every sequence of up to `depth` of the commands given
  (by increasing length), then seeded random walks, each on a fresh session, and looks for one that breaks an
  `invariant(name, check)` (the same `async` checks `holds` takes, checked on the fresh session and after every
  command and clock move) or "the system never dies" (a command, query or clock move that ends in a defect, or a
  handler that panics: always a failure, whatever `Deaths` says, as a death a model's sequence reaches is). <!-- test: src/verify/tests/driver.rs::a_death_is_reported_with_the_shortest_sequence_to_it --> <!-- test: src/verify/tests/driver.rs::a_panic_in_a_handler_is_a_death -->
  `.conforms_to(&reference)` sends every command, and every clock move of `act(c).at(t)`, to a reference driver
  too (the model the system is meant to behave as, `InMemory::new(model)`), asks both the probe queries given
  (`.probe(Q, input)`, `.probe_page(Q, input, page)`), and fails on the first reply, rejection or answer
  that differs, or on a reference that dies. <!-- test: src/verify/tests/driver.rs::a_reply_the_reference_does_not_give_is_a_divergence --> <!-- test: src/verify/tests/driver.rs::a_reference_that_dies_is_no_reference --> `.provide(value)` gives what the system is sent: a driver that knows
  its commands' types (`InMemory` and `AppDriver` do, through `Driver::declares`) sends each act with each
  value given of each request context its command declares, and fails, as a model's verification does, on a
  context a command declares with no value given (and on a service no command declares given more than once:
  only a command's context is tried with each value). <!-- test: src/verify/tests/driver_contexts.rs::each_act_is_sent_with_each_value_given_of_the_context_its_command_declares --> <!-- test: src/verify/tests/driver_contexts.rs::a_command_whose_context_is_given_no_value_fails_the_verification --> <!-- test: src/verify/tests/driver_contexts.rs::a_service_no_command_declares_given_more_than_once_fails_the_verification --> Everything is sent with what a story would carry: the first value
  of each context, as one value, then the values the last command that declares a context was sent with; so
  queries, checks and commands that declare none are sent with the values provided last, and a counterexample
  provides each value before what is sent with it, as one value (one alone, or their tuple), and nothing it is not
  sent with. <!-- test: src/verify/tests/driver_contexts.rs::each_act_is_sent_with_each_value_given_of_the_context_its_command_declares --> <!-- test: src/verify/tests/driver_contexts.rs::an_act_whose_command_declares_two_contexts_is_provided_both_as_one_value --> <!-- test: src/verify/tests/driver_contexts.rs::queries_and_commands_that_declare_none_are_sent_with_the_value_provided_last_the_first_to_begin_with --> <!-- test: src/verify/tests/driver_contexts.rs::the_first_value_of_each_context_is_provided_as_one_value_when_the_story_starts --> A value no command declares is not refused, as a model's verification refuses it: an app
  reads any service it is given, while the story carries it, so until a command that declares a context is sent
  with its own. <!-- test: src/verify/tests/driver_contexts.rs::a_value_no_command_declares_is_carried_until_a_command_is_sent_with_its_own --> Each value is a `RequestContext`, what a story provides, so a counterexample
  pastes; more contexts than four, which no story carries as one value, fail the verification. <!-- test: src/verify/tests/driver.rs::what_is_provided_reaches_every_command_query_and_check_and_starts_each_story --> <!-- test: src/verify/tests/driver_contexts.rs::more_contexts_than_a_story_carries_as_one_value_fail_the_verification --> An
  invariant's probe is a `Probe<'_, AsProvided>`, which carries nothing typed and asks with the values provided
  last: a query of a context they lack dies, as the system does (an inline closure names no type). A check the
  counterexample's `.holds(..)` runs too is generic over what its probe carries, as below, since that story's
  probe carries what the story was provided last. A driver that does not
  know its commands' types (`declares` is `None`, the default of a hand-written `Driver`) sends everything with
  the last value given of each type. <!-- test: src/verify/tests/driver_contexts.rs::a_driver_that_knows_no_command_sends_everything_with_the_last_value_given_of_each_type -->

```rust
# use alchemy_domain_test::context::CarriesFor;
# use alchemy_domain_test::driver::AppDriver;
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::query::PageOptions;
# use alchemy_domain_test::story::{Probe, Violation};
# use todo_service::*;
async fn the_counts_add_up<X>(probe: &mut Probe<'_, X>) -> Result<(), Violation>
where
    X: CarriesFor<(), Todos> + CarriesFor<(), TodoCounts>,   // an invariant's probe, or a story's
{
    let mut listed: Vec<Todo> = Vec::new();   // the todos, a page at a time
    let mut page = PageOptions::new().take(3);
    loop {
        let found = probe.query_page(Todos, (), page).await?;
        listed.extend(found.entries);
        match found.cursor {
            Some(cursor) => page = PageOptions::new().after(cursor).take(3),
            None => break,
        }
    }
    let done = listed.iter().filter(|todo| todo.done).count();
    let listed = Counts {
        open: i64::try_from(listed.len() - done).map_err(|error| error.to_string())?,
        done: i64::try_from(done).map_err(|error| error.to_string())?,
    };
    let counts = probe.query(TodoCounts, ()).await?;
    if counts == listed {
        Ok(())
    } else {
        Err(Violation::new(format!("TodoCounts answers {counts:?}, the todos listed are {listed:?}")))
    }
}
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let counted = AppDriver::<TodoApp>::new(Storage::CountedTable);

let commands = [
    act(AddTodo { id: "t-1", title: "milk" }),
    act(CompleteTodo { id: "t-1" }),
    act(RemoveTodo { id: "t-1" }),
];
Verify::driver(&counted)                    // the store that miscounts a second completion
    .commands(commands.clone())
    .invariant("TheCountsAddUp", the_counts_add_up)
    .depth(3)
    .run()
    .expect_err("TheCountsAddUp is broken");
Verify::driver(&counted)
    .commands(commands)
    .depth(3)
    .walks(0, 0)
    .conforms_to(&InMemory::new(todo_model()?))   // what the service is meant to answer
    .probe(TodoCounts, ())
    .run()
    .expect_err("it answers TodoCounts otherwise than its reference");
# Ok(())
# }
```

  Each property broken is reported with the shortest sequence found that breaks it, as a story to paste
  (`Breach::story` is that `Story`, to run): each command with what the system replied, ending with the step that
  fails against it (the invariant's `.holds(..)`, the command that died); for a divergence, with what the
  reference answered, so it passes against the reference and fails against the system (the second, above): <!-- test: src/verify/tests/driver.rs::a_reply_the_reference_does_not_give_is_a_divergence -->

```text
the system answers as its reference does is broken: they answer TodoCounts(()) differently
    the system    answered Counts { open: -1, done: 2 }
    the reference answered Counts { open: 0, done: 1 }
  The shortest sequence found that breaks it (3 commands: every shorter sequence was run), as a story, asserting what the reference answers:
    Story::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .query(TodoCounts, (), Counts { open: 0, done: 1 })

  ✓ the system never dies: checked, looked at 243 times
  ✗ the system answers as its reference does: broken, looked at 243 times
  ✓ the reference never dies: checked, looked at 243 times
  39 sequences run: every sequence of up to 3 commands, and no walks
```

  By increasing length, the first sequence found is a shortest one among those of the commands given. <!-- test: tests/verification/todo/invariants.rs::the_shortest_sequence_that_breaks_an_invariant_is_a_story --> <!-- test: tests/verification/todo/invariants.rs::no_sequence_of_two_commands_breaks_it --> One a walk
  finds is shrunk before it is kept (its commands left out a half, a quarter, ... then one at a time, as long as
  what is left still breaks the same property, each try on fresh sessions), so no single command of it can go;
  the report says which (`Found::Searched`, or `Found::Walk` with the walk and its length before). <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk --> The same
  seed runs the same walks and gives the same report. <!-- test: tests/verification/todo/walks.rs::the_same_seed_runs_the_same_walks_and_gives_the_same_report --> The last line says what was covered: the sequences run,
  the longest length run in full, the walks and their seed, and the runs it took to shrink. <!-- test: tests/verification/todo/walks.rs::a_walk_finds_a_longer_sequence_and_it_is_shrunk --> A sequence ends at a
  death; after a divergence it goes on against the system alone. <!-- test: src/verify/tests/driver.rs::a_sequence_ends_at_a_death_and_after_a_divergence_goes_on_against_the_system_alone --> A budget (`budget`, of sequences of up to
  `depth`) that runs out, a session that does not start, or no commands given fail it as not done. <!-- test: src/verify/tests/driver.rs::with_no_commands_nothing_is_verified --> <!-- test: src/verify/tests/driver.rs::a_session_that_does_not_start_stops_the_search --> <!-- test: src/verify/tests/driver.rs::a_budget_that_runs_out_leaves_the_search_undone -->
  `DriverReport` holds each breach's `Story`, whose values are shared, so unlike `Report` it is not `Send`.
- **A model as the reference.** A reference model decides the service's commands as any
  aggregate does (`impl Handles<AddTodo> for TodoItem`), and answers the service's queries with a handler of
  its own, as any model does (`impl Answers<TodoById> for TodoItems`, registered with
  `.query(TodoById, |_| TodoItems)`; see `examples/todo/src/todo_model.rs`). <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers --> A breach's story pastes into a `#[story]` and runs (see "Stories"). <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers -->
