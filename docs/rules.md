Up: [README.md](../README.md)

## Rules

A story checks one example. A rule says what is always true, and `Verify` looks for a sequence that breaks it:
an aggregate's `invariants()` and `transitions()`, and a model's `.invariant(..)`, `.relation(name, (A, B), ..)`,
`.eventually(..)` and `.sometimes(..)`. Every rule is a closure written in `rule!`: a model's
(`.invariant("NoNegativeCount", rule!(|world| ..))`), an aggregate's (`Invariant::new("NeverOverdrawn",
rule!(|account| ..))`, `Transition::new(..)`) and a decision's (`DecisionTransition::new(..)`). `rule!` keeps the
closure's text beside it for a lock to keep, as upstream's lock keeps each rule's source: a typed rule captures
nothing (it is a `fn`), so its text is all of it; `rule!` takes no function's name, which is not what the function
says; and `#[story]` leaves its literals as written. A rule of a model defined at run time is given with its text:
`rule!` of a closure in Rust, the function's own text in JavaScript. <!-- test: src/verify/tests/model_lock.rs::a_model_rule_is_locked_as_it_is_written --> <!-- test: tests/verification/decisions/verifying.rs::a_decisions_rule_is_locked_as_it_is_written --> <!-- test: tests/lock/reads.rs::a_rule_no_prover_reads_is_kept_as_written -->
`Verify` holds the state after every commit to the aggregate's invariants, and every step that records an event to
its transitions; a story does not (as upstream's, it checks an invariant only when a rewrite refolds an
instance), unless it enforces invariants (see "Enforcing invariants"). <!-- test: src/verify/tests/dynamic.rs::verify_holds_every_commit_to_the_rules_and_a_story_does_not --> <!-- test: tests/upstream/transitions.rs::the_search_finds_the_shortest_sequence_that_breaks_a_transition --> <!-- test: tests/history/rewrites/rewriting.rs::a_rewrite_that_breaks_an_invariant_fails_the_story --> <!-- test: tests/verification/enforced_invariants/stories.rs::with_the_option_the_command_that_would_break_one_fails_its_step -->

A transition reads the `Step` a command took (upstream's `Transition`): the state before it and after its events
(`before()`, `after()`), the command when it is a `C` (`command::<C>()`: `None` for any other, a decision's that
recorded on the instance included), the events it recorded on the instance (`events()`), and a request context
it was sent with (`get::<T>()`: `None` when the step's command does not declare it; `decide` reads its own with
`Cx::context`). <!-- test: tests/runs/provided_services.rs::a_context_a_command_does_not_declare_does_not_reach_its_step --> <!-- test: tests/verification/decisions/verifying.rs::an_aggregates_rule_is_held_to_what_a_decision_records_with_its_command --> <!-- test: tests/verification/decisions/verifying.rs::a_transition_reads_the_events_a_step_recorded --> A rule over two states reads only `before()` and `after()`:

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::aggregate::Transition;
# use bank_domain::{AccountEvent, AccountState, CurrentActor};
# #[derive(Block)]
# struct Account;
# impl Aggregate for Account {
#     type State = AccountState;
#     type Event = AccountEvent;
#     type Commands = ();
#     fn evolve(state: AccountState, event: &AccountEvent, envelope: &Envelope<'_>) -> AccountState {
#         bank_domain::Account::evolve(state, event, envelope)
#     }
fn transitions() -> Vec<Transition<Self>> {
    vec![
        Transition::new(
            "AClosedAccountStaysClosed",
            rule!(|step| {
                !matches!(step.before(), AccountState::Closed) || matches!(step.after(), AccountState::Closed)
            }),
        ),
        Transition::new(
            "OnlyAnAgentChangesTheOwner",
            rule!(|step| match (step.before(), step.after()) {
                (AccountState::Open(before), AccountState::Open(after)) if before.customer_id != after.customer_id => {
                    matches!(step.get(), Some(CurrentActor::Agent(_)))
                }
                _ => true,
            }),
        ),
    ]
}
# }
# assert_eq!(Account::transitions().len(), 2);
# Model::builder("Bank").aggregate(Account).build().unwrap();
```

A step that breaks one is reported with its command, `Account.OnlyAnAgentChangesTheOwner (transition) is broken:
ChangeOwner { .. } went from Account/a-1 Open(..) to Account/a-1 Open(..)`, and its story starts with what
`Verify::provide` gave. <!-- test: tests/stories/story/services.rs::verify_tries_each_value_of_a_context_and_its_story_provides_each --> The prover gives a transition the command and the request contexts it gives `decide`. <!-- test: tests/upstream/transitions.rs::a_transition_is_proved_for_the_commands_that_keep_it_and_broken_by_the_one_that_does_not -->

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::*;
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let accounts = Model::builder("Accounts").aggregate(Account).view(DailyOutflow).policy(|_| FraudReview).build()?;
Verify::new(&InMemory::new(accounts))
    .commands([
        act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
        act(DepositMoney { account_id: "a-1", amount: 700 }),
        act(WithdrawMoney { account_id: "a-1", amount: 400 }),
    ])
    .provide(CurrentActor::Customer("sam"))   // who sends them: each declares it; another .provide is tried too
    .answers::<Score>([Ok(Scored { risk: 0.05 }), Ok(Scored { risk: 0.99 }), Err(ScoringUnavailable)])   // FraudReview's call
    .check();
# Ok(())
# }
```

It runs every sequence of up to `depth` commands (default 2) with every answer given for each stubbed call, then
seeded random walks with random orders of concurrent work, letting the clock run out after each. <!-- test: tests/verification/upstream/walks.rs::verifying_a_model_walks_it_unless_told_not_to --> <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/verification/upstream/walks.rs::the_same_seed_walks_the_same_way --> <!-- test: tests/verification/upstream/eventually.rs::a_rule_false_along_the_way_holds_in_the_end --> <!-- test: tests/verification/upstream/walks.rs::a_rule_one_order_of_two_reactions_breaks_is_found_by_walks_and_not_by_the_search --> It looks for
every rule, and stops at none: a failure prints each rule broken with the shortest sequence found that breaks it
(`Breach::sequence`, of `Rule::breach`), as the steps of a story, the start of a regression test: each step a `story::ScriptStep`, which
prints itself as the story's code. <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule --> <!-- test: src/story/script/tests.rs::each_step_prints_as_the_code_of_a_story --> What ends the search early (a saga that dies, the model's code that panics)
is `Report::stopped`: the rule broken (of a `RuleKind` such as `NeverDies`), and its own story. <!-- test: src/verify/tests/deaths.rs::a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it --> <!-- test: src/verify/tests/deaths.rs::a_saga_that_dies_stops_the_search_with_its_own_story --> The story pastes into a `#[test] #[story]`
fn and runs once the driver is added (see "Stories"): a command refused is followed by its `.rejected(..)`, and
each step by what it committed on each instance (`.then(..)`), a decision's step on each instance it recorded on, as
upstream's story is. <!-- test: tests/verification/decisions/verifying.rs::a_step_that_breaks_a_decisions_rule_is_found_with_its_story --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule --> <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/verification/upstream/verify.rs::a_command_refused_on_the_way_prints_with_its_rejection -->
(A report holds each command, event, state and answer as its `Debug` text, since it spans every aggregate's types, so
it is `Send + Sync`, a driver's as a model's; the value itself is what `Verify` sends.)
`act(c).at(t)` sends a command at a time: the search moves its clock to `t` first (a `.clock(..)` step), unless
it is past `t` already. <!-- test: tests/verification/todo/conformance.rs::the_shortest_divergence_from_the_model_is_a_story_of_what_the_model_answers --> <!-- test: tests/verification/todo/conformance.rs::an_act_at_a_time_already_past_moves_no_clock_and_is_sent -->

A relation (upstream's `Domain.Relation`) is a rule about one instance of each aggregate it names, true of every
choice of them, no two the same: `.relation("ASeatedMemberHoldsTheirSeat", (Member, Seat), rule!(|(member, seat)| ..))`,
each an instance with its `id()` and `state` (an aggregate named twice is two instances of it). <!-- test: tests/verification/relations.rs::an_aggregate_named_twice_is_two_instances_of_it --> A model
defined at run time names the aggregates (`ModelSpec::relation(name, ["Member", "Seat"], ..)`). `Verify` checks
it whenever the model has settled (nothing is left to react), as a model's `.invariant(..)`; its report kind is `relation`, and it is never proved (see "What is
not ported"). <!-- test: tests/verification/upstream/relation/mod.rs::a_relation_is_checked_and_asking_for_it_to_be_proved_fails --> A relation over an aggregate the model lacks is refused when the model is built. <!-- test: tests/verification/relations.rs::a_relation_over_an_aggregate_the_model_lacks_is_refused -->

A model's rule reads the model through a `World`: each aggregate's instances with their states
(`instances(Account)`), every event they hold (`events(Account)`, upstream's `events` of each instance, as the
bank's `TransfersLoseNoMoney` sums them), each view's keys and what they emitted, each stream's entries, saga runs,
the vault and the clock. <!-- test: tests/verification/upstream/walks.rs::a_rule_five_commands_break_is_found_by_a_walk_and_not_by_two_commands --> <!-- test: tests/bank/projections.rs::a_rule_reads_the_events_an_aggregate_holds --> <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/runs/saga_runs.rs::the_world_reads_a_run_of_the_model_s_saga --> <!-- test: tests/bank/world_reads.rs::a_rule_reads_what_views_emitted_stream_entries_and_the_clock --> <!-- test: tests/history/vault/server_code.rs::a_rule_reads_which_keys_the_vault_has_shredded -->

### Enforcing invariants

By default a story and a host never call an aggregate's invariants on a commit, as upstream's runtime does not
(the conformance rig depends on it): a `decide` that forgets a check commits a state its invariants forbid, and
only `Verify` finds it. <!-- test: tests/verification/enforced_invariants/stories.rs::without_the_option_a_command_may_break_an_invariant --> <!-- test: tests/verification/enforced_invariants/hosts.rs::without_the_option_a_send_may_break_an_invariant --> `InMemory::enforce_invariants()` and `HostBuilder::enforce_invariants()` hold every
command to them as it commits: the events it would record are folded onto each instance they change, and when
the state they would leave breaks one of its aggregate's invariants, nothing of the command commits and it is a
defect. <!-- test: tests/verification/enforced_invariants/stories.rs::with_the_option_the_command_that_would_break_one_fails_its_step --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_send_that_would_break_one_is_a_defect_and_commits_nothing --> <!-- test: tests/verification/enforced_invariants/stories.rs::a_decision_commits_on_no_instance_when_it_would_break_one -->

```rust
# use alchemy_domain_test::host::{Host, HostError};
# use alchemy_domain_test::prelude::*;
# use std::convert::Infallible;
# #[derive(Clone, Debug, PartialEq, Message)]
# pub enum PurseEvent { Filled { amount: i64 }, Spent { amount: i64 } }
# #[derive(Clone, Debug, Default, PartialEq, Message)]
# pub struct Balance { pub balance: i64 }
# #[derive(Debug, Block)]
# pub struct Purse;
# impl Aggregate for Purse {
#     type State = Balance;
#     type Event = PurseEvent;
#     type Commands = Spend;
#     fn evolve(purse: Balance, event: &PurseEvent, _: &Envelope<'_>) -> Balance {
#         match event {
#             PurseEvent::Filled { amount } => Balance { balance: purse.balance + amount },
#             PurseEvent::Spent { amount } => Balance { balance: purse.balance - amount },
#         }
#     }
#     fn invariants() -> Vec<Invariant<Balance>> {
#         vec![Invariant::new("NeverNegative", rule!(|purse| purse.balance >= 0))]
#     }
# }
# #[derive(Clone, Debug, PartialEq, Message, Command)]
# pub struct Spend { pub purse: String, pub amount: i64 }
# impl Handles<Spend> for Purse {
#     fn target(command: &Spend) -> String { command.purse.clone() }
#     fn decide(_: &Balance, command: &Spend, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Infallible> {
#         Ok(vec![PurseEvent::Spent { amount: command.amount }])
#     }
#     fn reply(_: &Balance, _: &Spend) {}
# }
# fn purses() -> Model {
#     Model::builder("Purses").aggregate(Purse).build().unwrap()
# }
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let purse = Purse::at("p-1");
let failed = Story::new()
    .given(&purse, [PurseEvent::Filled { amount: 10 }])
    .when(Spend { purse: "p-1", amount: 30 })   // its decide does not check the balance
    .outcome_on(&InMemory::new(purses()).enforce_invariants())
    .unwrap_err();
assert_eq!(failed.reason(), "When: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'");

let host = Host::builder(purses()).enforce_invariants().build()?;
let Err(HostError::Defect(defect)) = host.send(Spend { purse: "p-1", amount: 30 }) else {
    panic!("the command is a defect");
};
# assert_eq!(defect.message(), "Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'");
# Ok(())
# }
```

Every command is held to them, whoever sends it: a story's `when` fails, a host's `send` answers
`HostError::Defect`, and a policy's reaction, a saga run or a scheduled command that sent it dies with the defect
(which fails a story unless a step asserts it). <!-- test: tests/verification/enforced_invariants/stories.rs::with_the_option_the_command_that_would_break_one_fails_its_step --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_send_that_would_break_one_is_a_defect_and_commits_nothing --> <!-- test: tests/verification/enforced_invariants/stories.rs::a_command_a_policy_sends_is_held_to_them --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_scheduled_command_dies_with_the_defect --> A decision is held to the invariants of every instance it records
on, and commits on none of them when one would break. <!-- test: tests/verification/enforced_invariants/hosts.rs::a_decision_that_would_break_one_commits_on_no_instance --> An instance a command records nothing on is not checked. <!-- test: tests/verification/enforced_invariants/stories.rs::a_command_that_records_nothing_on_an_illegal_instance_commits -->
Not held to them: the history a `given` places (a story may build an illegal state on purpose; the next command
that changes the instance must leave it legal), rewrites, which keep their own check (`InvariantBroken`), and
compactions. <!-- test: tests/verification/enforced_invariants/stories.rs::history_a_story_is_given_is_not_held_to_the_invariants --> `Verify` holds every commit to every rule itself, with the option or without it. <!-- test: tests/verification/enforced_invariants/verifying.rs::verify_finds_the_break_whether_the_story_enforces_invariants_or_not --> A model defined at
run time is held to the invariants its `AggregateSpec::invariant`s declare, and the option is the same
`Story`'s and `HostBuilder`'s. <!-- test: src/dynamic/binding/tests/enforced_invariants.rs::a_story_of_a_model_defined_at_run_time_enforces_its_invariants --> <!-- test: src/dynamic/binding/tests/enforced_invariants.rs::a_host_of_a_model_defined_at_run_time_enforces_its_invariants --> With it, an aggregate's `evolve` runs twice for each command that records on an
aggregate with invariants: once to fold the state its events would leave, and again as they commit. <!-- test: tests/verification/enforced_invariants/hosts.rs::with_the_option_evolve_runs_twice_for_each_command -->
(tests/verification/enforced_invariants)

Proving an aggregate's rules, rather than checking them: [Proving an aggregate's rules](proving-rules.md).
