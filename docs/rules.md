Up: [README.md](../README.md)

## Rules

A story checks one example. A rule says what is always true, and `Verify` searches for a sequence of commands that
breaks it: aggregate `invariants()` and `transitions()`, decision `transitions()`, and model-level `.invariant(..)`,
`.relation(..)`, `.eventually(..)`, and `.sometimes(..)` rules over `World`. Every rule closure is wrapped in
`rule!`, which records its source text so a lock file can detect edits. <!-- test: src/verify/tests/model_lock.rs::a_model_rule_is_locked_as_it_is_written -->

`Verify` sends every sequence up to `depth` across every provided `RequestContext` and stubbed external `answers`,
then runs seeded random walks in random orders of concurrent work. <!-- test: tests/verification/upstream/walks.rs::verifying_a_model_walks_it_unless_told_not_to --> <!-- test: tests/verification/upstream/walks.rs::the_same_seed_walks_the_same_way -->
It checks every rule without stopping at the first failure, printing the shortest sequence found for each breach
as a pasteable `Story::new()...` ending with `.holds_rule(..)`. <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule -->
Any panic or overflow in model code fails "the model's code never dies" with the shortest sequence that reaches it. <!-- test: src/verify/tests/deaths.rs::a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it -->

### Faults

By default `Verify` injects delivery faults (disable with `.redeliver(false)` / `.reorder(false)`):

- **Redelivery:** policy deliveries that called an external system or had a command refused run again with the same
  command ids, so already-accepted commands are deduplicated while repeated external calls are reported in
  `Report::repeated`. <!-- test: tests/verification/upstream/faults.rs::a_command_a_policy_sent_once_is_not_run_again_when_its_event_comes_again --> <!-- test: tests/verification/upstream/faults.rs::an_event_delivered_twice_is_handled_twice_and_only_the_kernels_command_ids_make_that_safe -->
- **Reordering:** ready reactions (policies, saga steps, scheduled commands) that conflict are also run in reverse
  order. <!-- test: tests/verification/upstream/faults.rs::two_reactions_to_one_event_run_in_either_order -->

A breach that only occurs under a fault or walk order is annotated in the printed story, since a plain story runs
ready work in registration order and delivers each event once. <!-- test: tests/verification/upstream/walks.rs::a_rule_one_order_of_two_reactions_breaks_is_found_by_walks_and_not_by_the_search -->

### Enforcing invariants

Stories and hosts do not enforce aggregate invariants on commit by default (matching upstream, so a missing check
in `decide` commits and is caught by `Verify`). <!-- test: tests/verification/enforced_invariants/stories.rs::without_the_option_a_command_may_break_an_invariant -->
Call `InMemory::enforce_invariants()` or `HostBuilder::enforce_invariants()` to reject any violating commit as a
defect; `given` history is never held to invariants so tests can seed illegal states. <!-- test: tests/verification/enforced_invariants/stories.rs::with_the_option_the_command_that_would_break_one_fails_its_step --> <!-- test: tests/verification/enforced_invariants/stories.rs::history_a_story_is_given_is_not_held_to_the_invariants -->

### Locks

`Verify::lock(file)` stores each rule's source text in a lock file so rules cannot be silently weakened or removed.
Under `CI`, new or modified rules fail without writing; `UPDATE_VERIFY_LOCK=1` updates the lock file.

For property-based testing, fuzzing, and Kani formal verification, see [Verifying Your App](verifying-your-app.md).
