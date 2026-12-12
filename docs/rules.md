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
```

A step that breaks one is reported with its command, `Account.OnlyAnAgentChangesTheOwner (transition) is broken:
ChangeOwner { .. } went from Account/a-1 Open(..) to Account/a-1 Open(..)`, and its story starts with what
`Verify::provide` gave. The prover gives a transition the command and the request contexts it gives `decide`.

```rust
Verify::new(&InMemory::new(bank()?))
    .commands([act(DepositMoney { .. }), act(WithdrawMoney { .. })])
    .provide(CurrentActor::Customer("sam"))   // who sends them: each declares it; another .provide is tried too
    .answers::<Score>([Ok(Scored { risk: 0.05 }), Ok(Scored { risk: 0.99 }), Err(ScoringUnavailable)])
    .check();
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
each an `Instance` with its `id()` and `state` (an aggregate named twice is two instances of it). A model
defined at run time names the aggregates (`ModelSpec::relation(name, ["Member", "Seat"], ..)`). `Verify` checks
it whenever the model has settled (nothing is left to react), as a model's `.invariant(..)`; its report kind is `relation`, and it is never proved (see "What is
not ported"). A relation over an aggregate the model lacks is refused when the model is built.

A model's rule reads the model through a `World`: each aggregate's instances with their states
(`instances(Account)`), every event they hold (`events(Account)`, upstream's `events` of each instance, as the
bank's `TransfersLoseNoMoney` sums them), each view's keys and what they emitted, each stream's entries, saga runs,
the vault and the clock.

### Enforcing invariants

By default a story and a host never call an aggregate's invariants on a commit, as upstream's runtime does not
(the conformance rig depends on it): a `decide` that forgets a check commits a state its invariants forbid, and
only `Verify` finds it. `InMemory::enforce_invariants()` and `HostBuilder::enforce_invariants()` hold every
command to them as it commits: the events it would record are folded onto each instance they change, and when
the state they would leave breaks one of its aggregate's invariants, nothing of the command commits and it is a
defect.

```rust
let failed = Story::new()
    .given(&purse, [PurseEvent::Filled { amount: 10 }])
    .when(Spend { purse: "p-1", amount: 30 })   // its decide does not check the balance
    .outcome_on(&InMemory::new(purses()).enforce_invariants())
    .unwrap_err();
assert_eq!(failed.reason(), "When: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'");

let host = Host::builder(purses()).enforce_invariants().build()?;
let Err(SendError::Defect(defect)) = host.send(Spend { purse: "p-1", amount: 30 }) else { .. };
```

Every command is held to them, whoever sends it: a story's `when` fails, a host's `send` answers
`SendError::Defect`, and a policy's reaction, a saga run or a scheduled command that sent it dies with the defect
(which fails a story unless a step asserts it). A decision is held to the invariants of every instance it records
on, and commits on none of them when one would break. An instance a command records nothing on is not checked.
Not held to them: the history a `given` places (a story may build an illegal state on purpose; the next command
that changes the instance must leave it legal), rewrites, which keep their own check (`InvariantBroken`), and
compactions. `Verify` holds every commit to every rule itself, with the option or without it. A model defined at
run time is held to the invariants its `AggregateSpec::invariant`s declare, and the option is the same
`Story`'s and `HostBuilder`'s. With it, an aggregate's `evolve` runs twice for each command that records on an
aggregate with invariants: once to fold the state its events would leave, and again as they commit.
(tests/verification/enforced_invariants)

### Proving an aggregate's rules

A search checks the sequences it runs. A proof covers every state the invariants allow and every input. Domain
types that are to be proved hold `Int` and `Str` in place of `i64` and `String`. These are this crate's own
values: concrete in stories and production, and symbolic only while a prover runs the real `decide`, `evolve` and
rules. The prover is the `alchemy-domain-prove` crate, which needs z3. The state, the commands and the request
contexts implement `Symbolic`, with `#[derive(Symbolic)]` (feature `derive`). The example bank derives it on its
aggregates' states and commands and on its request context, and `prove/tests/` proves its `Account` and its
`ContactDetails`, whose address is a `Sealed<Str>` (`Sealed<T>` is `Symbolic` when `T` is):

```rust
use alchemy_domain_prove::Prove;
use alchemy_domain_test::verify::RuleId;

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum AccountState { #[default] Unopened, Open(Open), Closed }          // every variant is explored

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Turn { pub id: Str, #[symbolic(range = 1..=5)] pub level: Int }   // a narrow integer (prove/tests/rules/ranges.rs)

Verify::new(&InMemory::new(bank()?))
    .commands([act(DepositMoney { .. }), act(WithdrawMoney { .. })])
    .provide(CurrentActor::Customer("sam"))
    .prove(Prove::new(Account))                         // every command Account lists, with any value of each context it declares
    .require_proved([RuleId::new("Account", "NeverOverdrawn")])   // reads Account.NeverOverdrawn
    .lock("verify.lock")
    .check();
```

A proof decides every command the aggregate lists in its `type Commands`, as upstream's proves the commands an
aggregate declares: `Prove::new(A)` compiles only when each of them is `Symbolic`, so none can be left out.

Each proof starts from a state its type allows (`Symbolic::allowed`: each `range` field in its range, each
`default` field at its default, each `Timestamp` in years 0000 to 9999), so it follows from the one before only
where every command leaves such a state. The prover proves that of each command too ("the state stays one its
type allows", `Proof::fits`), as upstream's proves each command keeps the state's schema. While a command may
leave one, or the initial state is not one, no rule of the aggregate is proved (`Unproved::Leaves`,
`Unproved::StartsOutside`): "not proved: proved only from a state its type allows, which Lower leaves: ..".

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
    nothing (`nothing in the model Bank decides C`).
  - a decision of the model that reads the aggregate, and so may record on it (proving decisions is not
    ported: see "What is not ported")
- `require_proved([..])` fails the verification for each named rule that is only checked, not looked at, or
  missing. A command that no state the invariants allow lets record an event (`accepted == Some(false)`) fails
  it too.
- A command a proof finds dying (overflowing, say) from a state the invariants allow, on inputs the real code
  confirms, is shown with its counterexample as story steps (`! Account.DepositMoney dies: ..`). By default
  (`Deaths::Shown`) that alone does not fail the verification, as upstream's `Verify` takes a handler that dies
  as keeping every rule. `.deaths(Deaths::Fail)` makes each fail it, as a death fails `Proof::proved` and
  upstream's `Prove`. A death a sequence the search runs reaches is another thing, and always fails the
  verification, whichever the setting (upstream's `Verify` finds the real code failing on a sequence, and is not
  verified): a panic of the model's code (an overflow, a `panic!`, a rule that panics) ends that sequence, and
  "the model's code never dies" is broken, with the panic's message and the shortest sequence found as the story,
  ending in `.when(C)  // dies: <message>` when it died deciding `C`, or in a `// dies: <message>` line when it
  died after (a policy, a saga, a view, a rule). The search catches the panic (`catch_unwind` around the one
  sequence, whose runtime is its own and dropped with it) and stops there, so the panic hook prints the panic's
  message and line once, into the test's captured output: it is not quieted. Under `panic = "abort"` there is
  nothing to catch: the panic aborts the test process with its message, as it does a story.
- `lock(file)` keeps each rule in a file:
  - An aggregate's invariant or transition is kept as what it means: solver formulas, one per shape of the state.
  - A rule changed so that the rules now allow a state the locked one refused fails, with that state.
  - A rewrite that says as much or more is kept.
  - A rule taken out fails.
  - A model's rule, or one no prover reads, is kept by name. So is a rule the prover cannot read (a symbolic
    value formatted, say, or the events of a command the aggregate does not list), and the report lists it under
    "Locked by name only". A rule over `step.events()` is read over what `decide` records for the command.
  - `UPDATE_VERIFY_LOCK=1` locks every rule as it is and reports what was let go. Under `CI` nothing is written,
    and a rule the file lacks fails. `lock_mode(LockMode::..)` overrides the environment.
- Without `prove`, `Verify` behaves as it does without a prover: every rule is at best `Checked`.

What a proof assumes, what it cannot do, and how it compares with upstream's is in
[`prove/README.md`](../prove/README.md).

