Up: [README.md](../README.md)

## Rules

A story checks one example. A rule says what is always true, and `Verify` looks for a sequence that breaks it:
an aggregate's `invariants()` and `transitions()`, and a model's `.invariant(..)`, `.relation(name, (A, B), ..)`,
`.eventually(..)` and `.sometimes(..)`.
`Verify` holds the state after every commit to the aggregate's invariants, and every step that records an event to
its transitions; a story does not (as upstream's, it checks an invariant only when a rewrite refolds an
instance), unless it enforces invariants (see "Enforcing invariants").

A transition reads the `Step` a command took (upstream's `Transition`): the state before it and after its events
(`before()`, `after()`), the command when it is a `C` (`command::<C>()`: `None` for any other, a decision's that
recorded on the instance included), the events it recorded on the instance (`events()`), and a request context
it was sent with (`get::<T>()`: `None` when the step's command does not declare it; `decide` reads its own with
`Cx::context`). A rule over two states reads only `before()` and `after()`:

```rust
# use alchemy_domain_test::prelude::*;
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
        Transition::new("AClosedAccountStaysClosed", |step| {
            !matches!(step.before(), AccountState::Closed) || matches!(step.after(), AccountState::Closed)
        }),
        Transition::new("OnlyAnAgentChangesTheOwner", |step| match (step.before(), step.after()) {
            (AccountState::Open(before), AccountState::Open(after)) if before.customer_id != after.customer_id => {
                matches!(step.get(), Some(CurrentActor::Agent(_)))
            }
            _ => true,
        }),
    ]
}
# }
# assert_eq!(Account::transitions().len(), 2);
# Model::builder("Bank").aggregate(Account).build().unwrap();
```

A step that breaks one is reported with its command, `Account.OnlyAnAgentChangesTheOwner (transition) is broken:
ChangeOwner { .. } went from Account/a-1 Open(..) to Account/a-1 Open(..)`, and its story starts with what
`Verify::provide` gave. The prover gives a transition the command and the request contexts it gives `decide`.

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
seeded random walks with random orders of concurrent work, letting the clock run out after each. It looks for
every rule, and stops at none: a failure prints each rule broken with the shortest sequence found that breaks it
(`Rule::story`), as the steps of a story, the start of a regression test: each step a `story::ScriptStep`, which
prints itself as the story's code. What ends the search early (a saga that dies, the model's code that panics)
is `Report::stopped`: the `ModelProperty` broken, and its own story. The story pastes into a `#[test] #[story]`
fn and runs once the driver is added (see "Stories"): a command refused is followed by its `.rejected(..)`, and
a story that answers a call asserts each event committed (`.then(..)`), as a story that looks inside the model must.
(A report holds each command, event, state and answer as its `Debug` text, since it is `Send + Sync` and spans every aggregate's types; the
value itself is what `Verify` sends.)
`act(c).at(t)` sends a command at a time: the search moves its clock to `t` first (a `.clock(..)` step), unless
it is past `t` already.

A relation (upstream's `Domain.Relation`) is a rule about one instance of each aggregate it names, true of every
choice of them, no two the same: `.relation("ASeatedMemberHoldsTheirSeat", (Member, Seat), |(member, seat)| ..)`,
each an `Instance` with its `id()` and `state` (an aggregate named twice is two instances of it). <!-- test: tests/verification/relations.rs::an_aggregate_named_twice_is_two_instances_of_it --> A model
defined at run time names the aggregates (`ModelSpec::relation(name, ["Member", "Seat"], ..)`). `Verify` checks
it whenever the model has settled (nothing is left to react), as a model's `.invariant(..)`; its report kind is `relation`, and it is never proved (see "What is
not ported"). <!-- test: tests/verification/upstream/relation/mod.rs::a_relation_is_checked_and_asking_for_it_to_be_proved_fails --> A relation over an aggregate the model lacks is refused when the model is built. <!-- test: tests/verification/relations.rs::a_relation_over_an_aggregate_the_model_lacks_is_refused -->

A model's rule reads the model through a `World`: each aggregate's instances with their states
(`instances(Account)`), every event they hold (`events(Account)`, upstream's `events` of each instance, as the
bank's `TransfersLoseNoMoney` sums them), each view's keys and what they emitted, each stream's entries, saga runs,
the vault and the clock.

### Enforcing invariants

By default a story and a host never call an aggregate's invariants on a commit, as upstream's runtime does not
(the conformance rig depends on it): a `decide` that forgets a check commits a state its invariants forbid, and
only `Verify` finds it. <!-- test: tests/verification/enforced_invariants/stories.rs::without_the_option_a_command_may_break_an_invariant --> <!-- test: tests/verification/enforced_invariants/hosts.rs::without_the_option_a_send_may_break_an_invariant --> `InMemory::enforce_invariants()` and `HostBuilder::enforce_invariants()` hold every
command to them as it commits: the events it would record are folded onto each instance they change, and when
the state they would leave breaks one of its aggregate's invariants, nothing of the command commits and it is a
defect.

```rust
# use alchemy_domain_test::host::{Host, SendError};
# use alchemy_domain_test::prelude::*;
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
#         vec![Invariant::new("NeverNegative", |purse| purse.balance >= 0)]
#     }
# }
# #[derive(Clone, Debug, PartialEq, Message, Command)]
# pub struct Spend { pub purse: String, pub amount: i64 }
# impl Handles<Spend> for Purse {
#     fn target(command: &Spend) -> String { command.purse.clone() }
#     fn decide(_: &Balance, command: &Spend, _: &Cx<'_>) -> Result<Vec<PurseEvent>, Never> {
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
let Err(SendError::Defect(defect)) = host.send(Spend { purse: "p-1", amount: 30 }) else {
    panic!("the command is a defect");
};
# assert_eq!(defect.message(), "Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'");
# Ok(())
# }
```

Every command is held to them, whoever sends it: a story's `when` fails, a host's `send` answers
`SendError::Defect`, and a policy's reaction, a saga run or a scheduled command that sent it dies with the defect
(which fails a story unless a step asserts it). <!-- test: tests/verification/enforced_invariants/stories.rs::with_the_option_the_command_that_would_break_one_fails_its_step --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_send_that_would_break_one_is_a_defect_and_commits_nothing --> <!-- test: tests/verification/enforced_invariants/stories.rs::a_command_a_policy_sends_is_held_to_them --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_scheduled_command_dies_with_the_defect --> A decision is held to the invariants of every instance it records
on, and commits on none of them when one would break. <!-- test: tests/verification/enforced_invariants/hosts.rs::a_decision_that_would_break_one_commits_on_no_instance --> An instance a command records nothing on is not checked.
Not held to them: the history a `given` places (a story may build an illegal state on purpose; the next command
that changes the instance must leave it legal), rewrites, which keep their own check (`InvariantBroken`), and
compactions. <!-- test: tests/verification/enforced_invariants/stories.rs::history_a_story_is_given_is_not_held_to_the_invariants --> `Verify` holds every commit to every rule itself, with the option or without it. <!-- test: tests/verification/enforced_invariants/verifying.rs::verify_finds_the_break_whether_the_story_enforces_invariants_or_not --> A model defined at
run time is held to the invariants its `AggregateSpec::invariant`s declare, and the option is the same
`Story`'s and `HostBuilder`'s. <!-- test: tests/verification/enforced_invariants/dynamic.rs::a_story_of_a_model_defined_at_run_time_enforces_its_invariants --> <!-- test: tests/verification/enforced_invariants/dynamic.rs::a_host_of_a_model_defined_at_run_time_enforces_its_invariants --> With it, an aggregate's `evolve` runs twice for each command that records on an
aggregate with invariants: once to fold the state its events would leave, and again as they commit.
(tests/verification/enforced_invariants)

Proving an aggregate's rules, rather than checking them: [Proving an aggregate's rules](proving-rules.md).
