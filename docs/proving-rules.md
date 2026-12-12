Up: [README.md](../README.md)

## Proving an aggregate's rules


A search checks the sequences it runs. A proof covers every state the invariants allow and every input. Domain
types that are to be proved hold `Int` and `Str` in place of `i64` and `String`. These are this crate's own
values: concrete in stories and production, and symbolic only while a prover runs the real `decide`, `evolve` and
rules. The prover is the `alchemy-domain-prove` crate, which needs z3. The state, the commands and the request
contexts implement `Symbolic`, with `#[derive(Symbolic)]` (feature `derive`). The example bank derives it on its
aggregates' states and commands and on its request context, and `prove/tests/` proves its `Account` and its
`ContactDetails`, whose address is a `Sealed<Str>` (`Sealed<T>` is `Symbolic` when `T` is; prove/README.md shows
the derive). `Verify` proves the rules it checks with a prover:

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::*;
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let lock = std::env::temp_dir().join(format!("rules-md-{}.lock", std::process::id()));
use alchemy_domain_prove::Prove;
use alchemy_domain_test::verify::RuleId;

Verify::new(&InMemory::new(Model::builder("Accounts").aggregate(Account).build()?))
    .commands([
        act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
        act(DepositMoney { account_id: "a-1", amount: 700 }),
        act(WithdrawMoney { account_id: "a-1", amount: 400 }),
    ])
    .provide(CurrentActor::Customer("sam"))
    .prove(Prove::new(Account))                         // every command Account lists, with any value of each context it declares
    .require_proved([RuleId::new("Account", "NeverOverdrawn")])   // reads Account.NeverOverdrawn
    .lock(&lock)                                        // a file kept with the tests: see `lock(file)` below
    .check();
# std::fs::remove_file(&lock)?;
# Ok(())
# }
```

A proof decides every command the aggregate lists in its `type Commands`, as upstream's proves the commands an
aggregate declares: `Prove::new(A)` compiles only when each of them is `Symbolic`, so none can be left out.

Each proof starts from a state its type allows (`Symbolic::allowed`: each `range` field in its range, each
`default` field at its default, each `Timestamp` in years 0000 to 9999), so it follows from the one before only
where every command leaves such a state. The prover proves that of each command too ("the state stays one its
type allows", `Proof::fits`), as upstream's proves each command keeps the state's schema. While a command may
leave one, or the initial state is not one, no rule of the aggregate is proved (`Unproved::Leaves`,
`Unproved::StartsOutside`): "not proved: proved only from a state its type allows, which Lower leaves: ..". <!-- test: prove/tests/rules/ranges.rs::an_initial_state_out_of_its_range_proves_nothing -->

A `Timestamp` holds an `Int` of milliseconds, so time is symbolic too. In a proof the clock (`cx.now()`, and
each event's `envelope.at()`) is one fresh time per command, any from 1970 to 2100, as upstream's prover takes
it, and a time a state or command holds is any time `Timestamp::parse` reads (years 0000 to 9999). Compare times,
and add `Duration`s to them or subtract them; `millis()`, `to_iso()` and formatting read a known time only, and a proof reports
them as not followed. A counterexample shows the time it ran at, and its story steps start with that
`.clock(..)`.

- A rule the prover proves against every command, and that holds on the initial state, is `Standing::Proved`
  when every command also leaves a state its type allows and the initial state is one (above). It
  is still searched. Otherwise it stands as the search leaves it, `Checked` or `Broken`, and `Rule::unproved`
  says why: the command and the verdict (`Violated` with the state, `NotTranslated` with the domain's line when
  it is known, `Bounded`, `Unknown`, `Misread`, `Unconfirmed`).
- A rule broken only from a state no sequence reaches is reported as upstream reports it: "not proved: C breaks
  it from S, a state the rules allow ... If none can, say so in an invariant". The counterexample follows as
  story steps, the counterexample's `.clock(..)` first (their values are `Debug` forms, as above). Each command a
  proof breaks a rule with is added to the commands the search sends, at the counterexample's time
  (`act(c).at(now)`): the search moves its clock there first, a `.clock(..)` step of the story. From a state a
  sequence reaches, the failure is then an ordinary broken rule with its story. The search's clock starts at
  2026-01-01 and only moves forward, so a counterexample at an earlier time is sent at the search's time: a rule
  broken only at such times stays not proved, with that wording and the counterexample's `.clock(..)`, even
  from a state a sequence reaches.
- A rule is not proved when the proof does not cover the model as `Verify` ran it. The report says which gap
  (`Gap`):
  - a command the aggregate lists that the proof leaves out: it has no `CommandProof` of it, or no `Row` of it in
    the rule (`Gap::Command`, "Withdraw is a command of Ledger that the proof does not cover: its prover left it
    out"). Commands are matched by type (`CommandProof::id`, `Row::id`), not by name. `Prove<A>` decides every
    command `A::Commands` lists, so only a `Prover` of your own can leave one out; a command of a model defined
    at run time has no type, and no proof covers it. The model sends a command the aggregate does not list to
    nothing (`nothing in the model Bank decides C`). <!-- test: prove/tests/verify/proved.rs::a_command_the_aggregate_does_not_list_is_decided_by_nothing -->
  - a decision of the model that reads the aggregate, and so may record on it (proving decisions is not
    ported: see "What is not ported")
- `require_proved([..])` fails the verification for each named rule that is only checked, not looked at, or
  missing. A command that no state the invariants allow lets record an event (`accepted == Some(false)`) fails
  it too. <!-- test: prove/tests/verify/not_proved.rs::a_command_never_accepted_fails_the_verification -->
- A command a proof finds dying (overflowing, say) from a state the invariants allow, on inputs the real code
  confirms, is shown with its counterexample as story steps (`! Account.DepositMoney dies: ..`). By default
  (`Deaths::Shown`) that alone does not fail the verification, as upstream's `Verify` takes a handler that dies
  as keeping every rule. <!-- test: src/verify/tests/deaths.rs::a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default --> `.deaths(Deaths::Fail)` makes each fail it, as a death fails `Proof::proved` and
  upstream's `Prove`. <!-- test: src/verify/tests/deaths.rs::a_command_that_dies_fails_the_verification_when_deaths_fail_it --> A death a sequence the search runs reaches is another thing, and always fails the
  verification, whichever the setting (upstream's `Verify` finds the real code failing on a sequence, and is not
  verified): a panic of the model's code (an overflow, a `panic!`, a rule that panics) ends that sequence, and
  "the model's code never dies" is broken, with the panic's message and the shortest sequence found as the story,
  ending in `.when(C)  // dies: <message>` when it died deciding `C`, or in a `// dies: <message>` line when it
  died after (a policy, a saga, a view, a rule). <!-- test: src/verify/tests/deaths.rs::a_death_a_sequence_reaches_fails_the_verification_with_the_shortest_story_to_it --> <!-- test: src/verify/tests/deaths.rs::a_death_after_a_command_is_sent_ends_the_story_after_it --> The search catches the panic (`catch_unwind` around the one
  sequence, whose runtime is its own and dropped with it) and stops there, so the panic hook prints the panic's
  message and line once, into the test's captured output: it is not quieted. Under `panic = "abort"` there is
  nothing to catch: the panic aborts the test process with its message, as it does a story.
- `lock(file)` keeps each rule in a file:
  - An aggregate's invariant or transition is kept as what it means: solver formulas, one per shape of the state.
  - A rule changed so that the rules now allow a state the locked one refused fails, with that state. <!-- test: prove/tests/lock/main.rs::a_weaker_rule_fails_with_a_state_it_lets_through -->
  - A rewrite that says as much or more is kept. <!-- test: prove/tests/lock/main.rs::a_rewrite_that_means_the_same_or_more_passes -->
  - A rule taken out fails. <!-- test: prove/tests/lock/main.rs::a_rule_taken_out_fails -->
  - A model's rule, or one no prover reads, is kept by name. So is a rule the prover cannot read (a symbolic
    value formatted, say, or the events of a command the aggregate does not list), and the report lists it under
    "Locked by name only". A rule over `step.events()` is read over what `decide` records for the command.
  - `UPDATE_VERIFY_LOCK=1` locks every rule as it is and reports what was let go. Under `CI` nothing is written,
    and a rule the file lacks fails. <!-- test: prove/tests/lock/main.rs::under_ci_nothing_is_written_and_a_rule_not_locked_fails --> `lock_mode(LockMode::..)` overrides the environment.
- Without `prove`, `Verify` behaves as it does without a prover: every rule is at best `Checked`. <!-- test: src/verify/tests/prover.rs::without_a_prover_nothing_is_proved -->

What a proof assumes, what it cannot do, and how it compares with upstream's is in
[`prove/README.md`](../prove/README.md).

