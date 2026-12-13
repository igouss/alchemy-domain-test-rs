Up: [README.md](../README.md)

## Rules

A story checks one example. A rule says what is always true, and `Verify` looks for a sequence of commands that
breaks it: an aggregate's `invariants()` (over a state) and `transitions()` (over the step a command took), and a
model's `.invariant(..)`, `.relation(..)`, `.eventually(..)` and `.sometimes(..)` (over the whole model, through
a `World`). Every rule is a closure written in `rule!`, which keeps the closure's text beside it, so a lock file
can fail a rule that changed. <!-- test: src/verify/tests/model_lock.rs::a_model_rule_is_locked_as_it_is_written -->

A transition reads the state before the command and after its events, the command, the events, and the request
context it was sent with:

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

`Verify` sends every sequence of up to `depth` commands, with every answer given for each stubbed call and every
value given of each request context, then seeded random walks in random orders of concurrent work: <!-- test: tests/verification/upstream/walks.rs::verifying_a_model_walks_it_unless_told_not_to --> <!-- test: tests/verification/upstream/walks.rs::the_same_seed_walks_the_same_way -->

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

It looks for every rule and stops at none. A failure prints each rule broken with the shortest sequence found
that breaks it, as a story that pastes into a `#[test] #[story]` fn: the start of a regression test (see
[Stories](stories.md)). The story ends with `.holds_rule(..)` of the rule it breaks, so pasted it fails on that rule. <!-- test: tests/verification/upstream/verify.rs::a_broken_rule_fails_with_the_sequence_as_a_story --> <!-- test: tests/stories/orders/verifying.rs::verify_finds_the_sequence_that_breaks_a_rule -->
A panic of the model's code on a sequence the search runs (an overflow, a `panic!`) always fails the
verification: "the model's code never dies" is broken, with the shortest story to it. <!-- test: src/verify/tests/deaths.rs::a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it -->

### Faults

The search runs each sequence with delivery going wrong as a platform's may, each fault on unless turned off, as
upstream's; the report's last line names those that ran ("with each event delivered twice, each reaction also run
behind the others that wait"), and `Report::faults` lists them.

- **An event delivered twice** (`.redeliver(false)` turns it off): delivery to a policy is at least once. A
  delivery that called an external system or had a command refused runs again once it ends, behind what else
  waits, and sends its commands under the same ids, so what it sent and was taken is taken once. <!-- test: tests/verification/upstream/faults.rs::a_command_a_policy_sent_once_is_not_run_again_when_its_event_comes_again -->
  Each call made again is listed under "Called again when an event is delivered again" and in
  `Report::repeated`: each has to be safe to repeat. <!-- test: tests/verification/upstream/faults.rs::an_event_delivered_twice_is_handled_twice_and_only_the_kernels_command_ids_make_that_safe -->
- **Reactions in either order** (`.reorder(false)`): reactions ready at once (policies' deliveries, saga steps,
  scheduled commands) run in no promised order, whatever order the model lists them in. The search also runs the
  one that ran first behind the others, where it conflicts with one of them, once for each command sent and each
  move of the clock. <!-- test: tests/verification/upstream/faults.rs::two_reactions_to_one_event_run_in_either_order -->

A sequence that breaks a rule only with a fault (or in an order a walk picked) is printed as a story with a line
saying so: a story runs what is ready in the order written and delivers each event once, so pasted it does not
replay that. A comment marks where a policy handled its event again. <!-- test: tests/verification/upstream/walks.rs::a_rule_one_order_of_two_reactions_breaks_is_found_by_walks_and_not_by_the_search --> <!-- test: tests/verification/upstream/faults.rs::an_event_delivered_twice_is_handled_twice_and_only_the_kernels_command_ids_make_that_safe -->

### Enforcing invariants

A story and a host do not hold commands to an aggregate's invariants as they commit, as upstream's runtime does
not (the conformance rig depends on it): a `decide` that forgets a check commits a state its invariants forbid,
and only `Verify` finds it. <!-- test: tests/verification/enforced_invariants/stories.rs::without_the_option_a_command_may_break_an_invariant -->
`InMemory::enforce_invariants()` and `HostBuilder::enforce_invariants()` hold every command to them, whoever sends
it: nothing of a command that would break one commits, and it is a defect. A story's `given` history is not held
to them, so a story can build an illegal state on purpose. <!-- test: tests/verification/enforced_invariants/stories.rs::with_the_option_the_command_that_would_break_one_fails_its_step --> <!-- test: tests/verification/enforced_invariants/stories.rs::history_a_story_is_given_is_not_held_to_the_invariants -->

Proving an aggregate's rules, rather than searching for a sequence that breaks them, is
[Proving an aggregate's rules](proving-rules.md).
