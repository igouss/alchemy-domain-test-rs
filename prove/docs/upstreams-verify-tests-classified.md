Up: [prove/README.md](../README.md)

## Upstream's Verify tests, classified

Each test of upstream's `packages/domain/test/` Verify, Transitions, Eventually, Guards, Walks, Time,
Relation and Sealed files is (a) mirrored as a native test that asserts the same outcome, (b) not mirrorable, with the
reason, or (c) a gap, with what porting it takes. A test that is (a) with a part (c) mirrors what the port has
and leaves the rest to the gap. The mirrors that need no solver are the library's `tests/verification/upstream/`; the ones
that prove are this crate's `tests/upstream/`; one module per upstream file in each, and each test names, in its
doc comment, the upstream test it mirrors. Sealed's two run the example bank's `ContactDetails`, so they sit with
its verification, in `tests/verify/contact.rs`. Upstream's explorer picks each command's input itself; a mirror gives
`Verify` the commands (`commands([..])`), and a proof varies them.

| file | upstream test | class | mirror, or why not |
| --- | --- | --- | --- |
| Verify | a model that keeps its rules is verified, and its sequences run on the real model | a | `tests/verification/upstream/verify.rs` `a_model_that_keeps_its_rules_is_verified` (the port runs only the real model) |
| Verify | a broken rule fails with the sequence as a story to paste into a test | a | `tests/verification/upstream/verify.rs` `a_broken_rule_fails_with_the_sequence_as_a_story`: both broken rules with their stories (a port bug, fixed: the search stopped at the first broken rule and reported the others `Checked`) |
| Verify | the implementation read is the one in the story's Layer, wherever its file is | b | which source file the TypeScript reader reads; the port reads no source |
| Verify | a model that does not do what the explorer read is not verified | b | agreement between the TypeScript reader and the code it read; the port runs the code |
| Verify | an aggregate is proved and searched in one call | a | `prove/tests/upstream/verify.rs` `an_aggregate_is_proved_and_searched_in_one_call`; `Count` also dies past the largest `i64`, where upstream's integers have none |
| Verify | a rule that is true and not proved says which state the proof started from | a | `prove/tests/upstream/verify.rs` `a_rule_true_and_not_proved_says_which_state_the_proof_started_from`; z3 starts `Capture` from `{ balance: 37, reserved: 54 }`, upstream's solver from `{ balance: 0, reserved: 1 }` |
| Transitions | a transition is proved for the commands that keep it, and broken by the one that does not | a | `prove/tests/upstream/transitions.rs`, same name: `NeverGoesDown`, `CountsWhatItWasAsked` (reads the command) and `OnlyAnAdminClears` (reads the sender, `Operator`), with the counterexample's context. Upstream's `Desk` middleware provides the `Operator` to every command; here each command declares it (`type Context = Operator`), so the counterexample is `Operator { admin: false }` as upstream's |
| Transitions | the explorer finds the shortest sequence that breaks a transition | a | `prove/tests/upstream/transitions.rs` `the_search_finds_the_shortest_sequence_that_breaks_a_transition`: `NotNegative` and `CountsWhatItWasAsked` proved, `NeverGoesDown` broken by `Count` then `Clear`; `OnlyAnAdminClears` too, its story providing the `Operator` |
| Eventually | a rule that is false along the way holds in the end, past the commands a caller sends | a | `tests/verification/upstream/eventually.rs` `a_rule_false_along_the_way_holds_in_the_end` |
| Eventually | a sequence that ends without it is found, and the check fails | a | `tests/verification/upstream/eventually.rs` `a_sequence_that_ends_without_it_is_found` |
| Guards | a command that takes the state out of its schema is not proved | a | `prove/tests/upstream/guards.rs` `a_command_that_takes_the_state_out_of_its_range_is_not_proved` and `a_rule_only_proved_from_a_state_in_range_is_checked` (a port bug, fixed: a `range` was assumed of the state a proof starts from and never proved of the state a command leaves, so `Gap`'s rule was proved) |
| Guards | code the explorer cannot read fails the check | b | the TypeScript reader's unread code; the port's search runs Rust, and what the prover does not follow is `NotTranslated` (`tests/rules/not_followed.rs`) |
| Guards | a command that is never accepted proves nothing | a, part c | `prove/tests/upstream/guards.rs` `a_command_that_is_never_accepted_proves_nothing`: the proof fails it, and the search without one fails too (its rule never looked at). (c): upstream's explorer lists the commands no sequence gets accepted (`report.dead`); porting takes counting, per command, the sequences that record an event, and a report line for each command at zero |
| Guards | an event named like its aggregate is not read as the aggregate | b | how the TypeScript reader resolves names; Rust resolves them |
| Guards | invariants written outside the definition are refused, not passed over | b | where the TypeScript reader finds invariants in source; here they are `Aggregate::invariants()` |
| Guards | a policy that starts a session as someone is followed | b | a policy the TypeScript explorer follows or skips; the port's search runs every policy |
| Guards | a policy the explorer leaves out fails the check until it is allowed by name | b | the same: no policy is left out, so there is no `allow.skipped` |
| Guards | arithmetic JavaScript rounds is not proved as if it were exact | b | JavaScript floats; an `Int` is an `i64` and its arithmetic is checked |
| Walks | a rule that takes five commands to break is found by a walk, and not by two commands | a | `tests/verification/upstream/walks.rs` `a_rule_five_commands_break_is_found_by_a_walk_and_not_by_two_commands` |
| Walks | the same seed walks the same way | a | `tests/verification/upstream/walks.rs` `the_same_seed_walks_the_same_way` |
| Walks | verifying a model walks it unless told not to | a | `tests/verification/upstream/walks.rs` `verifying_a_model_walks_it_unless_told_not_to` |
| Time | times are compared, moved and measured, and the clock in decide is the command's time | a, part c | `prove/tests/upstream/time.rs` `times_are_compared_and_moved_and_the_clock_in_decide_is_the_commands_time`, `ARenewalAddsATerm` (it reads the command) proved for each command. (c): `Grant` moves `now` by the command's `days`, and a `Timestamp` moves by a concrete `Duration` only (the mirror grants a fixed term): porting takes a span of symbolic milliseconds; `DateTime.distance` has no counterpart yet. A renewal past year 9999 leaves a time `Timestamp::parse` does not read, which the proof reports (upstream's `DateTime` has no last year) |
| Time | a month is not read, and neither is the clock outside decide | b | a `Timestamp` has no months, and the clock is only `cx.now()` and `envelope.at()`: neither can be written |
| Time | a predicted decision reads the clock as the time it is predicted at | a | `prove/tests/upstream/time.rs` `a_decision_reads_the_clock_as_the_time_it_is_made_at` (`decide` with a `Cx` at that time: `predict` is not ported) |
| Time | a command reads the clock as the time it is handled at | a | `prove/tests/upstream/time.rs` `a_command_reads_the_clock_as_the_time_it_is_handled_at` |
| Relation | relations that each side's decisions keep are proved together | a, part c | `tests/verification/upstream/relation/` `relations_each_sides_decisions_keep_are_checked`. (c): proving relations (Relations.ts) and decisions; porting takes the relation prover over every choice of instances, and the decision prover |
| Relation | a model whose declarations are thunks is proved as if given its props directly | b | lazy TypeScript declarations; a Rust model is built once |
| Relation | a relation too weak to prove itself is checked, and says what the proof fails on | a, part c | `tests/verification/upstream/relation/` `a_relation_is_checked_and_asking_for_it_to_be_proved_fails`; what the proof fails on is the relation prover (c) |
| Relation | a relation one decision breaks fails with the commands that break it | a | `tests/verification/upstream/relation/` `a_relation_one_decision_breaks_fails_with_the_commands_that_break_it` |
| Relation | an aggregate's own command that breaks a relation is named by the proof and found by the search | a, part c | `tests/verification/upstream/relation/` `an_aggregates_own_command_that_breaks_a_relation_is_found_by_the_search`; the proof naming it is the relation prover (c) |
| Sealed | a model with sealed fields is verified: its rules read the subject, never the value | a | `prove/tests/verify/contact.rs` `the_contact_details_are_proved_in_the_search`, on the example bank's `ContactDetails` (upstream's Roster `Member` keeps the same rule): `AnAddressIsSealedForItsCustomer` proved, as Bank.verify.test.ts has it |
| Sealed | an aggregate that takes a name sealed for someone else is shown the command | a | `prove/tests/verify/contact.rs` `an_address_sealed_for_someone_else_is_shown_the_command`: `ContactDetails` proved, and `Lax` (its `decide` without the subject check) violated by a `SetAddress` whose address is sealed for another subject |

Counts: Verify 4 a, 2 b. Transitions 2 a. Eventually 2 a. Guards 2 a (one with a part c), 6 b. Walks 3 a. Time
3 a (one with a part c), 1 b. Relation 4 a (three with a part c), 1 b. Sealed 2 a.

Other gaps the mirrors found, none a fault in what is ported: a `Timestamp` stops at year 9999, as `Timestamp::parse` does, so an aggregate that moves a stored time forward without bound (a lease only granted and renewed) is never proved here, where upstream's `DateTime` has no last year; porting takes a symbolic time wider than `parse` reads (a time past it already prints as `Timestamp::from_millis(..)`). Upstream's explorer picks command inputs itself
(`Verify.aggregate(Counter)` needs no commands), where `Verify` is given them; `Explore.check`'s `outcomes`
(the story to each event a command can record) and its walks summary (seed, count, longest) are not reported.

