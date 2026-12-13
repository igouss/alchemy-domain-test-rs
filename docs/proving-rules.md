Up: [README.md](../README.md)

## Proving an aggregate's rules

A search checks the sequences it runs. A proof covers every state the rules allow and every input. The prover
(feature `prove`) proves an aggregate's invariants and transitions by **running the real `decide`, `evolve` and
rule code symbolically**, with z3: it reads no source. Domain code is ordinary Rust over this crate's `Int` and
`Str`, which hold concrete values in a story, a test or production, and z3 terms while the prover runs. A domain
that is never proved can hold `i64` and `String`.

The state, the commands and the request contexts derive `Symbolic`; `#[symbolic(range = ..)]` keeps a field in
range, and every variant of an enum is explored:

```rust
# use alchemy_domain_test::prove::Prove;
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::prove::Proof;
# use bank_domain::Account;
# mod shown {
#     use alchemy_domain_test::prelude::*;
#     #[derive(Clone, Debug, PartialEq, Symbolic)]
#     pub struct Open { pub balance: Int }
#[derive(Clone, Debug, Default, PartialEq, Symbolic)]
pub enum AccountState { #[default] Unopened, Open(Open), Closed }   // every variant is explored

#[derive(Clone, Debug, PartialEq, Symbolic)]
pub struct Turn {                         // tests/rules/ranges.rs
    pub id: Str,
    #[symbolic(range = 1..=5)]            // a narrow integer
    pub level: Int,
}
# }

// type Commands = ((OpenAccount, DepositMoney, ..), (DebitTransfer, ..), RecordSettlement); in `impl Aggregate for Account`
let proof: Proof = Prove::new(Account)  // every command Account lists, each `Symbolic`, sent with
    .run();                                // any value of each request context it declares (its `context`)
# assert_eq!(proof.aggregate(), "Account");
```

`Verify` runs the same proof beside its search, and can require a rule to be proved: <!-- test: tests/verify/account.rs::the_account_is_proved_in_the_search -->

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::*;
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let lock = std::env::temp_dir().join(format!("rules-md-{}.lock", std::process::id()));
use alchemy_domain_test::prove::Prove;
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

`Prove::new(A)` decides every command the aggregate lists in `type Commands`, and compiles only when each is
`Symbolic`, so no command is left out. <!-- test: tests/verify/proved.rs::a_command_the_aggregate_does_not_list_is_decided_by_nothing -->

### What a proof starts from

Each proof starts from a state its type allows (each `range` field in its range), so it follows from the one
before only where every command leaves such a state: the prover proves that too, and while a command may leave
one, no rule of the aggregate is proved. <!-- test: tests/upstream/guards.rs::a_command_that_takes_the_state_out_of_its_range_is_not_proved -->
The clock is one fresh time per command, so code that reads it is proved for every time. <!-- test: tests/rules/clock.rs::a_rule_over_code_that_reads_the_clock_is_proved_for_every_time -->

A rule broken only from a state no sequence reaches is reported with the counterexample as a story: either some sequence reaches that state (and the search should send it), or none can, and an invariant
should say so: <!-- test: tests/verify/unreached.rs::a_rule_broken_only_from_unreached_states_is_checked_with_the_counterexample -->

```text
Dial.InRange is required to be proved, and is only checked

  ✓ Dial.InRange (invariant): checked, looked at 40 times
      not proved: Double breaks it from DialState { level: 541 }, a state the rules allow
      No sequence that was run reaches that state. If none can, say so in an invariant, and this one is proved.
      From that state, as a story:
        Story::new()
            .clock("1970-01-01T00:00:01.810Z")
            // from DialState { level: 541 }, a state the rules allow
            .when(Double)
            .then(&Dial::at("one"), [1082])
  11 sequences run
```

A command a proof finds dying (an overflow, say) is shown with its counterexample and, by default, does not fail
the verification, as upstream's `Verify` takes a handler that dies as keeping every rule; `.deaths(Deaths::Fail)`
makes it fail. A death a sequence the search runs reaches always fails it. <!-- test: src/verify/tests/prover_deaths.rs::a_command_that_dies_is_shown_and_does_not_fail_the_verification_by_default --> <!-- test: src/verify/tests/prover_deaths.rs::a_command_that_dies_fails_the_verification_when_deaths_fail_it -->

### Locks

`lock(file)` keeps each rule in a file, so a rule cannot be weakened unseen: a rule the
prover reads is kept as what it means, and a change that lets through a state the locked rule refused fails, with
that state; a rewrite that says as much or more passes. A rule no prover reads is kept as written. Under `CI`
nothing is written; `UPDATE_VERIFY_LOCK=1` locks every rule as it is. <!-- test: tests/lock/main.rs::a_weaker_rule_fails_with_a_state_it_lets_through --> <!-- test: tests/lock/main.rs::a_rewrite_that_means_the_same_or_more_passes --> <!-- test: tests/lock/main.rs::under_ci_nothing_is_written_and_a_rule_not_locked_fails -->

### Why the solver is a feature

The values live in the library and the solver does not: a domain crate names `Int`, `Str` and `Symbolic` without
z3, and an operation on a symbolic value goes through a crate-private backend the prover installs on its thread
while it runs domain code. z3 as a dependency of the library would be one of every domain crate; a third values
crate would buy nothing, since a domain crate depends on the library for `Aggregate` anyway, and the orphan rule
wants `Symbolic` implemented where `Redacted` is.

The feature downloads a prebuilt z3 as it builds (about 67 MB), needs `panic = "unwind"` (a path ends by
unwinding out of the domain's code), and a target z3 publishes a library for: Linux (glibc), macOS or Windows, on
x86-64 or arm64.

### More on the prover

- [How it relates to Verify](prover/how-it-relates-to-verify.md)
- [Lock files](prover/lock-files.md)
- [Where the commands come from](prover/where-the-commands-come-from.md)
- [Design of the explorer](prover/design-of-the-explorer.md)
- [Verdicts, compared with upstream](prover/verdicts-compared-with-upstream.md)
- [Tests](prover/tests.md)
- [What a proof assumes (`Proof::assumptions`)](prover/what-a-proof-assumes.md)
- [Limits and soundness](prover/limits-and-soundness.md)
- [Decisions (`src/decision.rs`): not ported](prover/decisions-not-ported.md)
- [Short of upstream's prover](prover/short-of-upstreams-prover.md)
- [Upstream's Verify tests, classified](prover/upstreams-verify-tests-classified.md)
- [Measured timings](prover/measured-timings.md)