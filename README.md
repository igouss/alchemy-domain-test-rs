# alchemy-domain-test

Given/when/then stories and rule verification for event-sourced domain models, in Rust.
A port of the testing framework of [`@alchemy.run/domain`](https://alchemy.run/domain) (`Story` and `Verify`),
with the small domain kernel the stories need to run a model in memory. Beyond upstream, it specifies and verifies
systems that are not event-sourced too, through a driver (see "Systems that are not event-sourced").

## A model

Commands ask for a change, the aggregate decides it, and events record what happened. The example bank
(`examples/bank`, the `bank-domain` crate the tests run), abridged:

```rust
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    AccountOpened { owner: Str, tax_id: Redacted<Str> },
    MoneyDeposited { amount: Int, balance_after: Int },
    MoneyWithdrawn { amount: Int, balance_after: Int },
    ..
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub struct AccountState { pub owner: Option<Str>, pub balance: Int, pub flagged: bool }

pub struct Account;
impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = (OpenAccount, DepositMoney, WithdrawMoney, FlagAccount);   // what it decides: one command, (A, B, ..) up to six (nest for more), or ()
    fn evolve(mut state: AccountState, event: &AccountEvent, _: &Envelope<'_>) -> AccountState {
        match event {
            AccountEvent::AccountOpened { owner, .. } => state.owner = Some(owner.clone()),
            AccountEvent::MoneyDeposited { balance_after, .. }
            | AccountEvent::MoneyWithdrawn { balance_after, .. } => state.balance = *balance_after,
            ..
        }
        state
    }
    fn invariants() -> Vec<Invariant<AccountState>> {
        vec![Invariant::new("NeverOverdrawn", |account| account.balance >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct DepositMoney { pub account_id: Str, pub amount: Int }
#[derive(Clone, Debug, PartialEq, Message)]
pub enum DepositRejection { TooLarge { max: Int }, AccountFrozen }
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Balance { pub balance: Int }

impl Command for DepositMoney {
    const NAME: &'static str = "DepositMoney";
    type Rejection = DepositRejection;
    type Reply = Balance;
}

impl Handles<DepositMoney> for Account {
    fn target(command: &DepositMoney) -> String { command.account_id.to_string() }   // the instance it is for
    fn decide(state: &AccountState, command: &DepositMoney, _: &Cx<'_>) -> Result<Vec<AccountEvent>, DepositRejection> {
        if command.amount > 10_000 {
            return Err(DepositRejection::TooLarge { max: 10_000.into() });
        }
        if state.flagged {
            return Err(DepositRejection::AccountFrozen);
        }
        Ok(vec![AccountEvent::MoneyDeposited { amount: command.amount, balance_after: state.balance + command.amount }])
    }
    fn reply(state: &AccountState, _: &DepositMoney) -> Balance { Balance { balance: state.balance } }
}

pub fn bank() -> Model {
    Model::builder("Bank")
        .aggregate::<Account>()
        .aggregate::<Transfer>()
        ..
        .build()
        .expect("the bank is well defined")
}
```

Amounts and ids are `Int` and `Str`, this crate's values: they hold an `i64` and a string in a story, print as
those do, and are symbolic while a prover runs the same code (see "Proving an aggregate's rules"). A domain
that is never proved can hold `i64` and `String` as well.

`use alchemy_domain_test::prelude::*;` brings what a domain crate and its tests use routinely: the traits
the blocks implement (with the `Message` and `Symbolic` derives), the values handlers are handed, and
`Model`, `Story` and `Verify`. Everything else has one home, a module named for its concept, and is imported
from there: `projection::{Input, StreamWrites}`, `query::{Page, PageRequest, Take}`, `story::StoryFailure`,
`verify::{Report, RuleId, Standing}`, `model::{DefinitionError, DefinitionProblem}`, and so on. The crate's
documentation lists the modules.

Every block declares its `NAME`; a command's is its tag (upstream's `_tag`), the name reports, proofs and
problems give it.

`build` checks the declaration and returns every problem in a `DefinitionError`, each a `DefinitionProblem` (its
`Display` is the message). A name is one type: two
aggregates, views, sagas, decisions or other blocks of one name are a problem, and so is a consumer (a view, a
policy, a projection, a rewrite, a compaction) that names a source by a type other than the model's of that
name. Aggregates and views share one namespace of streams (`name/id`), and a query is called beside them, the
streams and the aggregates' commands, so a view, a stream or a query named like another of those is a problem
(upstream's `DuplicateName`: `Two entities are named 'X'`), and no aggregate's or view's name may hold a `/`. A
query waits for (`Query::waits_for`) only projections, views and streams of the model (upstream's `UnknownWait`). A command has one decider: the aggregate that lists it in
its `type Commands`, or the decision whose command it is; two are a problem (one listed twice too). A command nothing in the model decides
fails the step that sends it (`nothing in the model Bank decides C`), or ends the task that does with a defect. A step, a command, or a saga an `Effects` call starts, that
names a type the model does not hold under its name fails the step, or ends the task with a defect, rather than
reading another type's data. A read of such a type (`Effects::state`, `view`, `entries`, or `World` in a rule)
finds what the model recorded for it, which is nothing: the initial state, no view key, no entries.

## Stories

A story is given/when/then over the real model, in memory. Policies, sagas and views run for real.
It fails on any event, rejection, external call or saga defect it does not account for, so a passing story
has accounted for every outcome.

```rust
#[test]
fn deposits_and_replies_with_the_balance() {
    let account = Account::at("a-1");
    Story::new(bank())
        .scenario()
        .given(&account, [AccountEvent::MoneyDeposited { amount: 50.into(), balance_after: 50.into() }])
        .when(DepositMoney { account_id: "a-1".into(), amount: 100.into() })
        .then(&account, [AccountEvent::MoneyDeposited { amount: 100.into(), balance_after: 150.into() }])
        .replied(Balance { balance: 150.into() })
        .when(DepositMoney { account_id: "a-1".into(), amount: 20_000.into() })
        .rejected(DepositRejection::TooLarge { max: 10_000.into() })
        .check();
}
```

`evolve` gets each event's `Envelope`: its instance, stream, number on the stream, commit time (`at()`),
command id and correlation id (the flow it belongs to: see "Telemetry"), as upstream's does, for state kept by commit time (a daily limit, say). In a proof the commit time
and `decide`'s `cx.now()` are one time per command, any time, so code that reads the clock is proved for every
time (see "Proving an aggregate's rules").

`decide` gets a `Cx` besides the state and the command (upstream's `DecideContext`): the clock (`cx.now()`), the
id the command was sent under (`cx.command_id()`, which its events' envelopes carry too), for an aggregate's
command its instance's version before it (`cx.version()`: a decision reads each instance's from its slot), what
was provided (`cx.get::<T>()`) and the decide span (`cx.annotate`). In a proof the id and the version are any.

`rejected` and `replied` type-check against the last `when`: they take only that command's `Rejection` and `Reply`.

| Step | What it does |
| --- | --- |
| `given(ref, events)` | Records history. It reaches views, never policies. |
| `when(command)` / `when_as(id, command)` | Sends a command (under `story:<step>`, or the id given), then runs every policy and saga until the model settles. Sent again under its id, a command is answered its first receipt and decided no more, so nothing it caused runs again; another command under the id is not applied, and is rejected as upstream's `CommandIdReused` (assert it with `reused(id)`). |
| `then(ref, events)` / `then_nothing(ref)` | The next events committed on that stream. Every committed event needs one. |
| `any_order([..])` / `in_order([..])` | Group events inside a `then` when the model does not order them. They nest. |
| `rejected(r)` / `replied(v)` | The last command's rejection or reply. An unasserted rejection fails the story. |
| `state(ref, expected)` / `state_is(ref, fn)` | An aggregate's state: the whole state, a pattern (`Matches`), or a predicate. |
| `view::<V>(key, expected)` / `view_is` / `view_none` | A view key's state, the same way. |
| `emitted::<V, _>(key, events)` / `emitted_nothing` / `emitted_is` | The events a view key emitted, in order (each a value or a pattern), or a predicate over its `Emission`s. |
| `streamed::<St, _>(key, entries)` / `streamed_nothing::<St>(key)` | The next entries appended to a stream key since the last `streamed` on it (each a value or a pattern); later ones stay new. |
| `query::<Q>(input, expected)` / `query_is` / `query_rejected` | Ask a query as the services provided so far: its answer matches (a value or a pattern), passes a check, or it refuses the caller (assert with `rejected` next; unasserted, the story fails). A paged query answers its first page at its default size. |
| `query_page::<Q>(input, page, expected)` / `query_rows` / `query_page_is` / `query_page_rejected` | The same for one page of an `AnswersPages` query (`PageOptions::new().after(cursor).take(n)`); `query_rows` expects the page's rows. A query that answers one result has no pages: these do not compile for it. |
| `provide(service)` / `provide_with(fn)` | Stands in for middleware: `decide` reads it with `cx.get::<T>()`. |
| `clock(Timestamp)` / `advance(Duration)` | Moves time forward: scheduled commands and saga waits that are due fire. A time before the clock's fails the step. |
| `call(\|op: &Op\| ..)`, `succeed` / `fail` / `die` | Check the arguments of a call to a stubbed operation, then answer it. `*_as("tag", ..)` when several wait. |
| `returned::<Op>(v)` / `failed::<Op>(e)` / `died::<Op>()` | How a real call (through `Story::adapter` or `adapter_exit`) ended. |
| `rewrite(ref, r)` / `rewrite_with(ref, r, options)` / `compact::<C>(ref)`, `quietly()` | Rewrite or compact an instance (see "Rewrites and compactions"); `quietly().rewrite(..)` hides the step from the `then`s after it. |
| `start::<S>`, `signal::<S, G>`, `saga::<S>(key, expected)` | Start a saga, complete a signal it waits on, check where a run is: a `SagaStatus` (`Died(defect)` must read the same), or `SagaExpected::Died` for any defect. |

A story runs **every order of concurrent work that can matter**: when several units of work (a policy's reaction
to one event, sends and all; a saga's step, which ends at each command it sends; a scheduled command firing) are
ready at once and **conflict**, it replays once per order, and every run must pass. Two units conflict when one
writes what the other reads or writes. A unit writes the streams it commits to, the view keys and stream keys
those commits reach, what it rewrites or compacts, a saga run it starts or ends, a schedule it arms, cancels
or fires, a signal it completes and a subject's key it shreds; it reads the instance each command it sends is
decided on (accepted or refused) and each instance a decision reads, what it asks `Effects` for (`state`,
`view`, `entries`, a run's `status` or `result`), a signal its run waits for and a subject's key it opens with.
Units that do not conflict commute, and one order covers them. This is more than upstream explores, which counts
only the streams a unit committed to: here a command refused in one order and accepted in another, a unit that
reads what another writes, a shred racing an open and a signal racing the run that waits for it are tried both
ways (tests/conflicts.rs). A failure in another order says which unit
ran before which. Units are known by where they came from (the policy, the event and the key; the saga run; the
scheduled command's id), so two alike in a report are still told apart.

A pattern stands in for an expected value where only some fields matter: implement `Matches<T>` for it, and its
`Debug` form is what a failure shows as expected. Every `Message` matches what equals it.

A field wrapped in `Redacted<T>` is compared by value but printed as `<redacted>`, in every report.

A failure prints the whole story:

```text
Then: on Account/a-1
  expected [MoneyWithdrawn { amount: 30, balance_after: 60 }]
  actual   [MoneyWithdrawn { amount: 30, balance_after: 70 }]

  ✓ 1 Given      Account/a-1: MoneyDeposited { amount: 100, balance_after: 100 }
  ✓ 2 When       WithdrawMoney { account_id: "a-1", amount: 30 }
  ✗ 3 Then       Account/a-1: expected MoneyWithdrawn { amount: 30, balance_after: 60 }
                              got      MoneyWithdrawn { amount: 30, balance_after: 70 }
  events so far
    Account/a-1: MoneyDeposited → MoneyWithdrawn
```

A report writes values with `{:?}` and names steps by this crate's names. A model defined at run time can
change that with `DynStory::dialect` (see "Models defined at run time"); the wasm binding uses it to write as
upstream does.

## Policies, sagas, external systems

```rust
impl Policy for FraudScreening {
    const NAME: &'static str = "FraudScreening";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

impl Reacts<Account> for FraudScreening {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyWithdrawn { amount, .. } if *amount >= 1000)
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let AccountEvent::MoneyWithdrawn { amount, .. } = trigger.event else {
            return;
        };
        let account_id = Str::from(trigger.source.id());
        if let Ok(scored) = cx.call(Score { account_id: account_id.clone(), amount }).await
            && scored.risk > 80
        {
            let _ = cx.send(FlagAccount { account_id, risk: scored.risk }).await;
        }
    }
}
```

A policy is registered by type, `.policy::<FraudScreening>()`, when it implements `Default` (a unit struct
derives it), or by a factory that gets the run's `Resources`, `.policy_with(|r| Notifier { outbox: r.shared() })`:
each run builds its own (see "Projections and streams"), and declaring it builds none. A saga, a projection, a query and a compaction register the same way.

`Effects` sends commands, calls operations, starts sagas, schedules commands, reads state and views, and in a
saga sleeps and waits for signals (`wait_for::<Approval>(timeout)`). See `examples/bank` for a bank with views,
policies and a transfer saga with a compensation, and `tests/` for its stories.

`schedule(command, due).await` sends a command later: `due` is a `Timestamp`, a `Duration`, or a `Due` with an id of
the caller's (`Due::after(an_hour).id("expire:h-1")`). Scheduling under an id the instance already has replaces
that command, pending or already run, so a deadline can be armed again; without an id the command gets one
derived as a send's, and replaces nothing. The `ScheduleReceipt` has the id; `unschedule(&instance, id)` cancels
the command, or says why it could not (`AlreadyExecuted`, `AlreadyCancelled`, `NotScheduled`), as upstream's
aggregate client does. Only an aggregate's command is scheduled: a decision's ends the task with a defect
(`TransferMoney cannot be scheduled`), as upstream's decision client dies.

`start(key, input).await` returns the saga's `Run`, and `saga::<S>(key).await` gets one started or not (a saga the
model does not run ends the task with a defect): `status()`, `signal::<G>(value)`
(the run gets the value when it waits for `G`, or at once if it does), and `result().await`, which waits for the
run to end (a run that dies takes the waiting task with it), as upstream's `Saga.Run` (Saga.ts) does.
`interrupt()` stops a run where it waits (upstream's `run.interrupt`, its engine's `interrupt`): a run waiting on a
signal, a sleep, a call or another run's result stops there, and one between waits at its next; it ends
`SagaStatus::Interrupted`, which is no death, so a story need not assert it (a `SagaExpected::Died` does not match
it). A run that has not started, or has ended, is left as it is. What waits for an interrupted run's result is
interrupted with it: a saga run ends interrupted too, and a policy's reaction fails the story (`policy P ← E (S#n)
was interrupted`), as upstream's interrupted reaction is one of its failures. A typed saga is stopped at its
`.await` and dropped, as a Rust future is cancelled: it has no compensations to run (upstream's
`withCompensation` is an Effect finalizer, and a Rust saga undoes what it did in its own code, as on a
rejection). A model defined at run time is told instead (see "Models defined at run time"), so it can undo what
it did before it ends. Among how a run ends, a death outranks a rejection, which outranks an interruption
(upstream's `statusOf`): an interrupted run that still returns its output ends interrupted. `Host::interrupt::<S>(key)`
does the same from outside.

A policy lists its sources (aggregates, or views' emitted events) and implements `Reacts<S>` for each, as a view
implements `Folds<S>`. It runs in order per key: its source instance, unless `keys` says otherwise (upstream's
policy `key` and `keyOf`). `fn keys(trigger: &Trigger<Booking>) -> Vec<To>` sends a trigger to other keys, each
optionally through a named route (`To::route("guest", id)`); the policy runs once per key and route, with them on
the `Trigger` (`trigger.key`, `trigger.route`), and triggers for one key run one at a time, whatever instance
(or source) they come from. A `Trigger` carries its event's envelope too: `seq`, `at`, and the `command_id` and
`correlation_id` of the command that recorded it (or that the view key emitting it folded): a policy over a wallet's deposits and the payments that move money out of it and
into another (routes `out` and `in`) runs each wallet's triggers in turn.

`all`, `join` and `race` wait on several effects at once, as upstream's `Effect.all`, `forEach` with
`concurrency` and `raceAll` do: two stubbed calls made in an `all` are both pending, in order, for the story to
answer in any order; a branch that dies kills the task; a stubbed call a lost `race` was waiting on is withdrawn. A real call a
lost `race` was waiting on is dropped unfinished: it stays recorded with no end, so the story fails on it as
unasserted, and `returned` says it has not ended. A task waits on one signal at a time.

An adapter (`Story::adapter`) returns a `Result`; `Story::adapter_exit` returns an `Exit`, whose `Die(defect)`
kills the policy or saga run that made the call, as a defect in a real system would. A `Defect` is said in words
(upstream's `String(defect)`, which is how two compare) and may carry the value it died with
(`Defect::with_value(message, value)`, read back with `defect.value::<T>()`; `Defect::with_val` and `val()` at
run time): a died run's status (`SagaStatus::Died`, `Host::status`, `Host::deaths`) keeps it, and a task waiting
for the run's result dies with that same defect, as upstream's `Run.result` does.

## Views

A view folds events into state per key. It lists its sources on its type, as a policy does: aggregates, or other
views' emitted events (`Emitted<V>`), so views can be built over views (a cycle is a `DefinitionError`). It
implements `Folds<S>` for each source it lists, and is registered once, `.view::<LargeMovements>()`.

```rust
impl View for LargeMovements {
    const NAME: &'static str = "LargeMovements";
    type State = Movements;
    type Event = MovementEvent; // `Never` for a view that emits nothing
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for LargeMovements {
    fn fold(mut state: Movements, fold: &Fold<'_, Account>) -> Movements { .. }
    fn emit(fold: &Fold<'_, Account>, before: &Movements, after: &Movements) -> Vec<MovementEvent> { .. }
}

Model::builder("Bank")
    .aggregate::<Account>()
    .view::<LargeMovements>()
    .view::<RepeatedMovements>() // sources.from::<Emitted<LargeMovements>>()
    .policy::<MovementReview>() // impl Reacts<Emitted<LargeMovements>>
```

- `keys` sends an event to keys other than its source's id (it gets the source's state too, so a view over a
  view can key by it), each optionally through a named route (`To::route("sender", from)`); `fold.route` says
  which. Every route shares the view's one key space.
- `Fold` carries the key, route, source, event, the source's state after it (a view's, or `()` for an
  aggregate), its sequence number and time, and the `command_id` and `correlation_id` of the command that
  recorded it. A view with `State = ()` keeps no state of its own.
- `emit` returns the events the view emits for one fold, given the key's state before and after. Each is
  delivered, with the view's state, to the views and policies over `Emitted<V>` (`Trigger::state`), and recorded
  per key for the `emitted` steps (`World::emitted`). A view emits only its `Event` type: the type is its
  declaration. A model defined at run time declares its tags with `ViewSpec::events`, and an event it does not
  declare fails the story.
- History (`given`) reaches views, and what they emit reaches other views, never policies.

## Decisions

A decision decides one command against several aggregate instances at once: it reads every instance the
command names, decides against all their states together, and records events on them. Every event commits,
or none does. It keeps no state of its own: each instance folds what is recorded on it with its own `evolve`,
so views, projections, policies and each aggregate's rules see those events like any other. The model of
`tests/decisions/`, whose accounts move money with a decision (the example bank moves it with a saga):

```rust
impl Command for TransferMoney {
    const NAME: &'static str = "TransferMoney";
    type Rejection = InsufficientFunds;
    type Reply = Balance;
}

impl Decision for Transfer {
    const NAME: &'static str = "TransferMoney";
    type Command = TransferMoney;
    type Reads = (Slot<Account>, Slot<Account>);   // a Vec<Slot<A>> for several, a tuple of up to 6
    fn reads(cmd: &TransferMoney) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())         // an id per slot
    }
    fn decide((from, to): &mut Self::Reads, cmd: &TransferMoney, _: &Cx<'_>) -> Result<(), InsufficientFunds> {
        let balance = from.state().balance;
        if cmd.amount > balance {
            return Err(InsufficientFunds { balance });
        }
        from.record(AccountEvent::TransferSent { to: cmd.to.clone(), amount: cmd.amount });
        to.record(AccountEvent::TransferReceived { from: cmd.from.clone(), amount: cmd.amount });
        Ok(())
    }
    fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
        from.state().clone()
    }
}

Model::builder("Bank").aggregate::<Account>().decision::<Transfer>()
```

- `when`, `fx.send` and `Verify`'s `act` take a decision's command like any other; `then` asserts each
  instance's events. A rejection records nothing; recording nothing accepts the command.
- A decision records only on what it read: an instance it did not read has no `Slot`. Two slots of one
  instance are one instance: what either records commits on it, in the order recorded.
- The instances commit in the order of their streams' names (`Account/a` before `Account/b`), as upstream's
  Kernel commits them. A slot's `state` and `version` are as the decision read them; in `reply`, as they are
  after the events.
- `fx.send_as(id, command)` sends under an id of the policy's or saga's own (upstream's `send(command, {
  commandId })`): sent again under it, the command is answered its first receipt; another command under it
  is not applied, `Refused::CommandIdReused`. `fx.send` sends under an id derived for it.
- `fx.send` returns a `Receipt { reply, commits, events }`: each stream the command was decided on, with its
  version after it, and the events it committed. An aggregate's command has one; a decision's has every instance it read, in the order they commit,
  whether it recorded there or not. A service `provide_with` makes sees every instance the command names
  (`Sent::targets`), in the order the decision names them.
- A decision reading an aggregate the model lacks is a problem of the model (`build` refuses it). A model
  without the decision fails the `when` that sends its command.
- `transitions()` (upstream's decision `transitions`) are rules about each step it takes, about the instances
  together, which no one aggregate's rule can say. A `DecisionStep` has each instance as the decision read it
  (`before()`) and as it is after its events (`after()`), the command, and the events (`events()`, or
  `events_of::<A>()`):

  ```rust
  fn transitions() -> Vec<DecisionTransition<Self>> {
      vec![DecisionTransition::new("MoneyIsConserved", |step| {
          let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
          total(step.after()) == total(step.before())
      })]
  }
  ```

  As upstream's (Decision.ts: "Nothing runs one when a command arrives"), a story never holds a command to
  them. `Verify` holds every step that records an event to them, as upstream's search does (ModelSearch.ts),
  and reports one broken as `TransferMoney.MoneyIsConserved (transition) is broken`, with the sequence. They
  are checked, never proved: upstream's `Prove.decision` is not ported (`Unproved::Decision`). The dynamic
  layer's `DecisionSpec::transition` takes a `StepVal`.
- `Reads` is sealed: a `Slot<A>`, a `Vec<Slot<A>>` or a tuple of up to six of those (nested for more). The
  aggregates a decision reads come from that type, so what the model checks it hosts cannot differ from what the
  decision reads. A slot is named where `decide` takes the tuple apart (upstream names it in `reads: {from, to}`).

## Projections and streams

A projection consumes events into a store it owns: a table, an index, or a stream. It holds its store (as a
policy holds its ports), lists its sources and the streams it writes, and implements `Projects<S>` per source:

```rust
use alchemy_domain_test::projection::{Input, StreamWrites};

impl Projection for Ledger {
    const NAME: &'static str = "Ledger";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Account>()
            .rewrites::<Account>()   // see "Rewrites and compactions"
            .from::<Transfer>();
    }
}

impl Projects<Transfer> for Ledger {
    fn consumes(event: &TransferEvent) -> bool { .. }                  // upstream's `on`
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::TransferRequested { from, to, .. } => {
                vec![To::route("out", from.clone()), To::route("in", to.clone())]   // a transfer lands on both accounts
            }
            _ => Vec::new(),
        }
    }
    fn project(&self, input: &Input<'_, Transfer>, writes: &mut StreamWrites) -> Result<(), Defect> {
        self.store.upsert(..);                                           // keyed by input.envelope.stream and seq
        Ok(())
    }
}

Model::builder("Bank")
    .projection_with(|r| Ledger { store: r.shared() })   // each run its own Rc<LedgerStore>
    .projection::<AccountCards>()                    // sources.from::<Account>().writes::<AccountCard>()
    .stream::<AccountCard>()                     // impl Stream for AccountCard { type Event = CardEvent; }
```

- An `Input` carries the key and route it was routed to, the source, the event, the source's state (a view's,
  or `()`), the event's `Envelope` (for a view's event: `View/key`, its emission's number, and the command
  that caused it) and its `position` in the key's input log (routes to one key share it).
- Inputs are handled one at a time, in order per key, as the event commits: a projection is a read, like a view
  fold, and orders nothing. History (`given`) reaches projections. An `Err` from `project` is a defect, and the
  story fails with `a policy or projection failed: projection Ledger ← .. died: ..`.
- A stream is a keyed, append-only log. `writes.append::<AccountCard>(event)` appends to the input's key, and
  `writes.replace::<AccountCard>(events)` replaces what was appended to it for the input (see "Rewrites and
  compactions"); either handler may do either, applied in the order written, as upstream's `Stream.append` and
  `Stream.rewrite` may be called in either (Model.ts `streamHost`). Only the stream's one writer may write (a
  stream with two writers is a `DefinitionError`, as is a stream not in the model). Read it with the `streamed` steps, `World::entries::<St>(key)` in a rule, or `Effects::entries`.
- Upstream runs a projection at least once per input: make its writes idempotent. A story hands each input over
  once.
- A model holds factories, not handlers. Each run of it (each order of concurrent work a story explores, each
  sequence `Verify` runs) builds its policies, projections, queries, sagas and compactions afresh, over one new
  `Resources` per run, as upstream builds a story's Layer per order: no run sees what another wrote. A store
  its projection writes and its queries read is `r.shared::<LedgerStore>()` in each one's factory
  (`projection_with`, `query_with`, `paged_query_with`, `policy_with`, `saga_with`, `compaction_with`). A handler that shares nothing
  implements `Default` and registers by type (`.projection::<AccountCards>()`), which builds a new one per run
  the same way. Registering never builds one: `sources` is a function of the type. A story checks the run's store with
  `.resource::<LedgerStore>(|ledger| ..)`, which fails the step when no handler shares one or the check fails.

## Queries

A query answers a question across keys from a store a projection writes. Like a command, it declares its
input, what it answers and what it refuses with (`Query`, upstream's declaration); its handler checks who
asks (a service the story provided), then reads, scoped to what the caller may see. The handler is `Answers`,
which answers one result, or `AnswersPages`, which answers a `Page` of rows at a time:

```rust
use alchemy_domain_test::query::{Page, PageRequest, Take};

impl Query for AccountMovements {
    const NAME: &'static str = "AccountMovements";
    type Input = ForAccount;
    type Output = Page<LedgerRow>;
    type Rejection = NotYourAccount;
}

impl AnswersPages for AccountMovements {
    type Row = LedgerRow;

    fn take(&self) -> Take {
        Take { default: 2, max: 3 }   // omit for upstream's 50 and 500
    }

    fn answer_page(&self, input: &ForAccount, page: &PageRequest, ask: &Ask<'_>) -> Exit<Page<LedgerRow>, NotYourAccount> {
        let owner = ask.world().state(&Account::at(&input.account)).owner;
        if let (Some(CurrentActor::Customer(caller)), Some(owner)) = (ask.get::<CurrentActor>(), owner)
            && *caller != owner
        {
            return Exit::Failure(NotYourAccount { account: input.account.clone() });
        }
        Exit::Success(self.store.page(|row| row.account == input.account, page))
    }
}

Model::builder("Bank").paged_query_with(|r| AccountMovements { store: r.shared() })
```

A query that answers one result implements `Answers` instead (`fn answer(&self, input, ask) -> Exit<Output, Rejection>`)
and registers with `query` / `query_with`.

- `Ask` reads the model as it stands (`ask.world()`: aggregates, views, streams), the provided services and
  the clock. A paged query gets the page asked for, `take` clamped between 1 and its `max` (its `default`
  when the caller does not say), and answers `Page { entries, cursor }` (`cursor: None` on the last page).
- Page sizes are an option of the implementation, as upstream's `toLayer(build, { take })`: `take` is read
  once from the value each run builds, so a factory may choose them. Upstream declares `paged`; here the
  handler trait decides it: `AnswersPages` fixes `Query::Output` to `Page<Row>`, so the two cannot disagree.
- `Exit::Failure` refuses the caller: a `query_rejected` step expects it, and a later `rejected` asserts it;
  unasserted, the story fails `the query X was rejected with R, which no step asserts`. `Exit::Die` is a
  defect: the story fails `X died: ..`.
- In a story, views and projections run as events commit, so a query always reads its own writes: upstream's
  `waitsFor` and `atLeast` have nothing to wait for. `waitsFor` is still declared (`Query::waits_for`, with
  `waits.projection::<Ledger>()`, `.view::<V>()`, `.stream::<S>()`), and the model refuses a wait for what it does
  not hold (`Total waits for Ledger, which is not in the Domain`); `atLeast` is not part of the trait.

## Rewrites and compactions

A rewrite changes the events an instance has already recorded: to remove personal data, or to correct what
should never have been stored. Its value is its input; `event` keeps (`Some` of the same event), replaces
(`Some` of another) or removes (`None`) each stored event, given its envelope:

```rust
impl Rewrite for ForgetOwner {
    const NAME: &'static str = "ForgetOwner";
    type Aggregate = Account;
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::AccountOpened { owner, tax_id } if *owner == self.owner => {
                Some(AccountEvent::AccountOpened { owner: Str::default(), tax_id: tax_id.clone() })
            }
            ..                                           // the owner a roll-up carries, the same way
            other => Some(other.clone()),
        }
    }
}

impl Compaction for BringForward {
    const NAME: &'static str = "BringForward";
    type Aggregate = Account;
    fn rollup(&self, account: &AccountState, _id: &str, _version: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::BalanceBroughtForward { owner: account.owner.clone(), balance: account.balance, flagged: account.flagged }]
    }
}

Model::builder("Bank")
    .rewrite::<ForgetOwner>()
    .rewrite::<DeleteAccount>()                  // fn deletes(&self) -> bool { true }
    .compaction::<BringForward>()                    // BringForward: Default, or compaction_with(|r| ..): `archive` keeps what it replaces

story().scenario()
    .given(&sam, [opened("sam"), deposited(100, 100)])
    .rewrite(&sam, ForgetOwner { owner: "sam".into() })
    .view::<AccountHolder>("sam-1", Holder { owner: Some(Str::default()), .. })
    .compact::<BringForward>(&sam)
    .then(&sam, [AccountEvent::BalanceBroughtForward { .. }])
```

- A rewrite refolds the instance's state from its kept events. Sequence numbers never change: a removed event
  leaves a gap, and the next commit continues from the version. If the state breaks one of the aggregate's
  `invariants()`, nothing changes and it is refused with `InvariantBroken` (the story fails `Rewrite: X would
  leave Account/a-1 breaking its invariant 'NeverOverdrawn'`). A delete (`deletes()`) removes every event, the
  state and the commands scheduled on the instance, and keeps the version; it breaks no invariant.
- Then every view is rebuilt from the events as they are now, including the copies of events a compaction
  removed. Each projection is handed every input that changed (`Rewrites<S>`, listed with `.rewrites::<S>()`
  after `.from::<S>()`), as upstream's in-memory platform takes a rewrite's revisions (InMemory.ts `reviseIntake`,
  Kernel.ts `projectionRewrites`): an input whose event, source state or routes to its key changed, or that the
  key is no longer given, is a new row of the key's input log, one `Rewritten` per route the key had or has, with
  the event `before` and `after` (`None` where the key was not given it on that route before, or is no longer),
  the source's state now (`None` for an event that is gone) and the row's position, after every input the key
  was given before. An event a rewrite newly gives a key is an ordinary input there, handed to `project`.
  `writes.replace::<St>(events)` replaces what the projection appended to a stream for that input (upstream's
  `reviseEntries`, Platform.ts): entries keep their seq, extra ones go, extra events are appended.
  `writes.append::<St>(event)` appends after every entry the key has, as upstream admits it (InMemory.ts
  `admitStreamWrite`: the row is after the key's last). Policies and sagas are not told: what they did has
  happened.
- A rewrite reaches each projection that consumes its aggregate, or a view built from it (upstream's
  `rewriteReach`): a typed rewrite's `event` is given every event, so every one may change (a model defined at
  run time narrows it by tag: see "Models defined at run time"). Each run of the model
  builds its handlers first, and a projection a rewrite reaches that does not follow it (no `Rewrites<S>` for that
  source) refuses the model then, with every such pair (upstream's `MissingRewriteHandler`, as its Layer is
  built): a story fails with that `DefinitionError` before its first step, and `HostBuilder::build` answers
  `BuildError::Refused`. A rewrite that does nothing is still written down.
- A run is named by an id; a run with an id the instance has seen changes nothing and returns its receipt
  (`RewriteReceipt { stream, rewrite_id, changed }`). `RewriteOptions` (upstream's `Rewrite.Options`) is the
  one set of options of every caller: `RewriteOptions::id("forget-1")` names the run, and without one the caller
  names it (`story:<step>` in a story, the next id of the step in a policy or saga, `host:<n>` on a host).
  A story's `rewrite_with`, `cx.rewrite_with` and a host's `rewrite_with` take it.
- `quietly()` before a story's `rewrite` or `compact` (upstream's `quietly`): the `then`s after it see nothing of
  it, neither the events it replaced nor the roll-up. It is a story's alone: a host has no `then`s.
- A compaction's `after_events` (upstream's `after: { events }`, an option of the compaction's implementation):
  past that many events since it last compacted, an instance compacts by itself after its own commit. A lossy
  roll-up there changes nothing; a failing `archive` is one of the run's failures (the commit stands).
- `rewritten(receipt)` (upstream's `client.rewritten`, on a host): upstream waits until every consumer took the
  rewrite. Here the views and projections take it before the rewrite returns, so it answers at once: `Ok`, or
  `NeverRan` (no run under that id on the instance) or `Untaken` (a projection failed taking it, with the
  failures).
- A compaction commits its roll-up, hands what it replaces to `archive` (an `Err` is a defect), then removes it.
  Folding the roll-up from the initial state and from the current one must give the state back, or it is
  refused with `CompactionLossy`. Views and projections receive the roll-up like any other event, except a
  view key that already folded the events it replaces, which keeps what it built. Policies never receive it.
- From a policy or a saga: `cx.rewrite(&instance, rewrite).await` and `cx.compact::<C>(&instance).await` (the run's
  own `C`).
  In a story, a `then` after a `rewrite` or `compact` step sees what commits after it, and what was new
  before it; the roll-up is new.

## Sealed values and the vault

A field that identifies someone is a `Sealed<T>` (upstream's `Domain.Sealed`, Vault.ts): a value sealed under one
subject's key. `decide`, `evolve`, views and projections carry it and cannot read it; it opens where it is served,
and shredding the subject's key leaves every copy unreadable without changing a stored event. The people model
(`examples/people`, the `people-domain` crate) keeps a customer's address so:

```rust
pub type Address = Sealed<Str>;

// The runtime seals every plain value a command carries as it arrives, before it is decided or stored:
// `#[derive(Message)]` visits every field, nested ones included (an `Option<Address>`, a `Vec<Address>`).
#[derive(Clone, Debug, PartialEq, Message)]
pub struct SetAddress { pub customer_id: Str, pub address: Address }

impl Command for SetAddress {
    const NAME: &'static str = "SetAddress";
    // ..
}

// A client sends the value plain, with the subject whose key seals it.
SetAddress { customer_id: "c-1".into(), address: Sealed::plain("c-1", "1 Main St".into()) };

// A query opens it where it serves it: `None` once the key is shredded.
ask.open(&address)

// A saga forgets a customer; a story does the same with a step.
cx.shred("c-1").await;
Story::new(people()).scenario()
    .when(set_address)
    .then(&contact, [ContactEvent::AddressSet { address: Sealed::in_test("c-1", "1 Main St".into()) }])
    .shred("c-1")
    .query::<CustomerAddress>(of("c-1"), None)
    .check();
```

- **Sealing.** The runtime seals every command as it arrives (`when`, a policy's or saga's `send`) and as it is
  scheduled (upstream's `settle`), so its `decide` and everything after see the sealed value. A command needs no
  code for it: `Message::seal` visits every field (`#[derive(Message)]` writes it; each field's type is a
  `Message` too), and only the runtime has a `Seal` to hand it.
- **Unsealed.** An event that holds a value still plain, made with `Sealed::plain` anywhere but in a command, is
  never stored (upstream's `Unsealed`, as its Kernel encodes an event): not on a commit (a command's, a
  decision's, a `given` step's), a rewrite's replacement or a roll-up, nor in a view's emitted events or a
  projection's stream. What recorded it dies with `Unsealed: AddressSet holds a value for c-1 that was never
  sealed: seal it with the Vault, or send it in a command`, rendered as an undeclared event is: `When: Unsealed:
  ...`, `Given: ...`, `Rewrite: ...`, `Compact: ...`, a policy's or projection's `... died: Unsealed: ...`, a
  saga's run that dies with it, a view's `a policy or projection failed: Unsealed: ...`.
- **The story's vault** is upstream's `VaultTest`: it encrypts nothing, so a value always seals the same way and a
  story expects it with `Sealed::in_test(subject, value)`. A `Sealed` shows how it is held:
  `Sealed { subject: "c-1", clear: "1 Main St" }`, or `plain` before a command carried it in.
- **Opening**: `Ask::open` in a query, `Effects::open` in a policy or saga, `World::vault()` for a model rule. A
  plain value opens as it is; a sealed one opens until its subject is shredded. `Effects::seal` seals in server
  code (upstream's `vault.seal`), and `Effects::settle(value)` seals each value a message carries still plain,
  as the runtime seals a command as it arrives (upstream's `settle`, Model.ts, over its internal `vault.settle`).
- **Shredding**: `Effects::shred(subject)` (a step of its own in a saga), or the story's `shred` step. A subject
  sealed for again stays shredded, as in `VaultTest`.

## Telemetry

A story records the spans and metrics upstream's engine records (Telemetry.ts, with the spans of Kernel.ts,
Model.ts, Saga.ts, ExternalSystem.ts and Query.ts) when it is given somewhere to put them: a `Tracer` and a
`Meter` (`alchemy_domain_test::telemetry`), with `Story::tracer`, `Story::meter`, or both at once with
`Story::telemetry`. Without them it records nothing and builds no attribute. A model defined at run time is
given them the same way: its `DynStory` is a `Story`. `Verify` never records any.

`Recorder` is both, in memory, for a test to read back: every span in the order it started (name, context,
parent, kind, attributes in the order first set, events, links, and whether it is open or how it ended), lookups by
name (`named`, and `one`, which says what it found when it is not exactly one), counters by their exact attributes
and histogram observations. Its ids count up, as hex at OpenTelemetry's widths (32 digits a trace, 16 a span).

```rust
let recorder = Recorder::new();
Story::new(bank())
    .telemetry(recorder.clone())
    .scenario()
    .when(DepositMoney { account_id: "a-1".into(), amount: 20_000.into() })
    .rejected(DepositRejection::TooLarge { max: 10_000.into() })
    .check();

let decide = recorder.one("Domain.decide Account.DepositMoney").unwrap();
assert_eq!(decide.attribute(DomainAttribute::Outcome), Some(&"TooLarge".into()));
```

(The same example is a doctest of `Recorder`, so it compiles.)

| Span | Kind | Parent and links | Attributes |
| --- | --- | --- | --- |
| `Domain.send A.C` / `Domain.send D` | client | the span it is sent from (for a story's `when`: the span the story runs in, if any) | `domain.aggregate`, `domain.id` (or `domain.decision`), `domain.command_id`, `domain.correlation_id`, `domain.outcome` |
| `Domain.decide A.C` / `Domain.decide D` | server | its send; a scheduled command's links to the schedule span instead | `domain.aggregate`, `domain.command`, `domain.id`, `domain.stream` (or `domain.decision`, `domain.command`), `domain.command_id`, `domain.correlation_id`, `domain.outcome`; accepted: `domain.events`, and on an instance `domain.version` and an event per event (its tag, with `domain.seq`) |
| `Domain.schedule A.C` / `Domain.unschedule A` | client | the span it is scheduled from | `domain.aggregate`, `domain.command_id`, `domain.correlation_id` / `domain.aggregate`, `domain.id`, `domain.command_id` |
| `Domain.policy P` | consumer | the commit's decide span; one per event and key, its routes inside | `domain.policy`, `domain.key`, `domain.source`, `domain.seq`, `domain.event`, `domain.command_id`, `domain.correlation_id` |
| `Domain.view V` | consumer | the commit's decide span; history is not traced, nor any fold on a `Host` built with `trace_views(false)` (upstream's `telemetry: { views: false }`) | `domain.view`, `domain.key`, `domain.batch`, and the policy's delivery attributes |
| `Domain.projection P` | consumer | a root, linked to each input's decide span, the link with `domain.correlation_id`, `domain.stream`, `domain.seq` | `domain.projection`, `domain.key`, `domain.batch`, `domain.correlation_id`, `domain.correlation_ids` |
| `Domain.saga S` | consumer | a root, linked to the span that started the run (for a story's `start`: the span the story runs in, if any) | `domain.saga`, `domain.key`, `domain.correlation_id` |
| `Domain.external S.op` | client | the policy's or the run's span | `domain.system`, `domain.operation` |
| `Domain.query Q` | internal | the span the story runs in, else a root | `domain.query`, `domain.outcome`, and a page's `domain.query.rows` |
| `Domain.rewrite A.R` / `Domain.compact A.C` | client | the span it runs in | `domain.aggregate`, `domain.id`, a rewrite's `domain.rewrite_id` |
| `Domain.compaction C` | internal | its compact span, around `archive` | `domain.aggregate`, `domain.id`, `domain.events` (how many it archives) |

- A command's rejection is its outcome: `domain.outcome` is the rejection's tag and both spans end as a success.
  A defect ends a span as one, a saga's rejection and a refused call as a failure, and whatever is still open when
  a run ends (a saga run waiting for a signal, a call nobody answered) as interrupted: every span ends.
- The **correlation id** names a flow. A story's command's is its own id (`story:2`); what a policy sends or
  schedules in reaction keeps its trigger's, a saga run takes its starter's (or its key, started by a story), and
  what its steps send keep it, as does a scheduled command. Events carry it in their `Envelope`
  (`correlation_id`); history and a compaction's roll-up are flows of their own, named after their command id.
- What happens now continues the trace (a policy's reaction is the decide span's child); what runs later starts
  its own and links to its cause: a scheduled command's decide (with no send: upstream's timer commits it on the
  server), a saga run, a projection batch.
- A handler annotates the span it runs in with `cx.annotate(key, value)` in `decide`, `Effects::annotate` in a
  policy or a saga, `Ask::annotate` in a query, and reads its context with `span()`. Nothing from a payload is
  recorded otherwise. A value is read only when a tracer records it, so a proof's symbolic values never are.
- A handler in another language that opens a span of its own inside the one it runs in (upstream's
  `Effect.withSpan` around a client's `send`) acts through `DynEffects::in_span(context)`: what it sends,
  schedules, unschedules, calls, rewrites or compacts there is that span's child, and a saga run it starts links
  to it. Its tracer minted the context; the runtime only passes it on (tests/telemetry/dynamic.rs).
- A story runs in a span with `Story::continuing(context)`, as upstream's runs inside the test's current span:
  what its steps start (a command's send, a query, a rewrite, a compaction) continues it, and a saga run a step
  starts links to it. Without it each starts a trace of its own (tests/telemetry/queries.rs, dynamic.rs).
- **A block that observes itself.** Upstream's Layers trace two blocks inside their implementations: a saga's run
  (`Saga.toLayer` wraps every handler in `observeRun`) and an external system's operations (`ExternalSystem.toLayer`
  wraps every implementation in `observeOps`). A host that runs such implementations says so in the dynamic layer,
  and the runtime then records neither the span nor the metric, and hands the implementation what it traces with:
  - `SagaSpec::observes_runs()`: no `Domain.saga` span and no `domain.runs` for the saga. Its run's handler reads
    what started it with `DynEffects::run_cause()`: the flow (`correlation_id`) and the span to link to (`trace`).
    What the run sends inside the span its handler opens goes through `DynEffects::in_span`.
  - `DynStory::adapt_operation_observing(operation, adapter)`: no `Domain.external` span and no
    `domain.external.calls` for its calls. The adapter is given each call's arguments and the span of the task
    making the call, which its own span continues. A stubbed call is still recorded by the runtime: the story
    answers it, and no implementation runs.

  Typed sagas and adapters record as before; nothing is switched off (tests/telemetry/observing.rs).
- A tracer that does not record a span answers `None` from `Tracer::start`: the runtime then has no span there,
  as with no tracer (nothing annotates or ends it, and what it would have parented starts a trace of its own).
- Metrics, by upstream's names and attributes: `domain.commands` (aggregate, command, outcome),
  `domain.command.duration` (aggregate, command; 0 on a story's clock, which stands still while a command is
  decided), `domain.events` (aggregate, event), `domain.runs` (kind, consumer, outcome: `ok` or `failed`, a
  saga's rejection tag; an interrupted saga run counts `ok`, as upstream's `outcomeOf` finds no failure in it, and
  its span ends interrupted), `domain.lag` (kind, consumer), `domain.projection.batch_size` (consumer),
  `domain.queries` (query, outcome) and `domain.external.calls` (system, operation, outcome).
- **Every run is recorded.** A story runs once per order of its concurrent work that can matter (see "Stories"),
  and each run records its own traces: a `Recorder` holds them all. A story with one order runs once, as
  upstream's does (tests/telemetry/runs.rs).

## Rules

A story checks one example. A rule says what is always true, and `Verify` looks for a sequence that breaks it:
an aggregate's `invariants()` and `transitions()`, and a model's `.invariant(..)`, `.relation::<(A, B)>(..)`,
`.eventually(..)` and `.sometimes(..)`.
`Verify` holds the state after every commit to the aggregate's rules; a story does not (as upstream's, it checks an
invariant only when a rewrite refolds an instance), unless it enforces invariants (see "Enforcing invariants").

```rust
Verify::new(&story)
    .commands([act(DepositMoney { .. }), act(WithdrawMoney { .. })])
    .answers::<Score>([Ok(Scored { risk: 5.into() }), Ok(Scored { risk: 99.into() }), Err(ScoringUnavailable)])
    .check();
```

It runs every sequence of up to `depth` commands (default 2) with every answer given for each stubbed call, then
seeded random walks with random orders of concurrent work, letting the clock run out after each. It looks for
every rule, and stops at none: a failure prints each rule broken with the shortest sequence found that breaks it
(`Rule::story`), as the steps of a story, the start of a regression test. What ends the search early (a saga that
dies, the model's code that panics) is `Report::stopped`, with its own story. Values in those steps are
their `Debug` forms, which are not always Rust: write a `String` or `Str` field's `"a-1"` as `"a-1".into()` (an
`Int` field's `5` as `5.into()`), and a `Timestamp` field's bare `2026-01-01T00:00:00.000Z` as
`Timestamp::parse("2026-01-01T00:00:00.000Z").unwrap()`. The `.clock(..)` steps are written as Rust already.
(A report holds each value as its `Debug` text, since it is `Send + Sync` and spans every aggregate's types; the
value itself is what `Verify` sends.)
`act(c).at(t)` sends a command at a time: the search moves its clock to `t` first (a `.clock(..)` step), unless
it is past `t` already.

A relation (upstream's `Domain.Relation`) is a rule about one instance of each aggregate it names, true of every
choice of them, no two the same: `.relation::<(Member, Seat)>("ASeatedMemberHoldsTheirSeat", |(member, seat)| ..)`,
each an `Instance` with its `id()` and `state` (an aggregate named twice is two instances of it). A model
defined at run time names the aggregates (`ModelSpec::relation(name, ["Member", "Seat"], ..)`). `Verify` checks
it whenever the model has settled (nothing is left to react), as a model's `.invariant(..)`; its report kind is `relation`, and it is never proved (see "What is
not ported"). A relation over an aggregate the model lacks is refused when the model is built.

### Enforcing invariants

By default a story and a host never call an aggregate's invariants on a commit, as upstream's runtime does not
(the conformance rig depends on it): a `decide` that forgets a check commits a state its invariants forbid, and
only `Verify` finds it. `Story::enforce_invariants()` and `HostBuilder::enforce_invariants()` hold every
command to them as it commits: the events it would record are folded onto each instance they change, and when
the state they would leave breaks one of its aggregate's invariants, nothing of the command commits and it is a
defect.

```rust
let failed = Story::new(purses())
    .enforce_invariants()
    .scenario()
    .given(&purse, [PurseEvent::Filled { amount: 10 }])
    .when(Spend { purse: "p-1".into(), amount: 30 })   // its decide does not check the balance
    .outcome()
    .unwrap_err();
assert_eq!(failed.reason(), "When: Spend would leave Purse/p-1 breaking its invariant 'NeverNegative'");

let host = Host::builder(purses()).enforce_invariants().build()?;
let Err(SendError::Defect(defect)) = host.send(Spend { purse: "p-1".into(), amount: 30 }) else { .. };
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
(tests/enforced_invariants)

### Proving an aggregate's rules

A search checks the sequences it runs. A proof covers every state the invariants allow and every input. Domain
types that are to be proved hold `Int` and `Str` in place of `i64` and `String`. These are this crate's own
values: concrete in stories and production, and symbolic only while a prover runs the real `decide`, `evolve` and
rules. The prover is the `alchemy-domain-prove` crate, which needs z3. The state, the commands and the request
contexts implement `Symbolic`, with `#[derive(Symbolic)]` (feature `derive`). The example bank derives it on its
aggregates' states and commands and on its request context, and `prove/tests/` proves its `Account`:

```rust
use alchemy_domain_prove::Prove;
use alchemy_domain_test::verify::RuleId;

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub struct AccountState { pub owner: Option<Str>, pub balance: Int, pub flagged: bool }

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct FlagAccount { pub account_id: Str, #[symbolic(range = 0..=255)] pub risk: Int }   // a narrow integer

Verify::new(&story)
    .commands([act(DepositMoney { .. }), act(WithdrawMoney { .. })])
    .prove(Prove::<Account>::new()                          // every command
        .context::<CurrentActor>())                         // Account lists; a context absent, or any value
    .require_proved([RuleId::new("Account", "NeverOverdrawn")])   // reads Account.NeverOverdrawn
    .lock("verify.lock")
    .check();
```

A proof decides every command the aggregate lists in its `type Commands`, as upstream's proves the commands an
aggregate declares: `Prove::<A>::new()` compiles only when each of them is `Symbolic`, so none can be left out.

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
    out"). Commands are matched by type (`CommandProof::id`, `Row::id`), not by name. `Prove::<A>` decides every
    command `A::Commands` lists, so only a `Prover` of your own can leave one out; a command of a model defined
    at run time has no type, and no proof covers it. The model sends a command the aggregate does not list to
    nothing (`nothing in the model Bank decides C`).
  - a decision of the model that reads the aggregate, and so may record on it (proving decisions is not
    ported: see "What is not ported")
  - a service given with `.provide` that the proof does not vary with `.context::<T>()`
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
    value formatted, say), and the report lists it under "Locked by name only".
  - `UPDATE_VERIFY_LOCK=1` locks every rule as it is and reports what was let go. Under `CI` nothing is written,
    and a rule the file lacks fails. `lock_mode(LockMode::..)` overrides the environment.
- Without `prove`, `Verify` behaves as it does without a prover: every rule is at best `Checked`.

What a proof assumes, what it cannot do, and how it compares with upstream's is in
[`prove/README.md`](prove/README.md).

## Models defined at run time

`alchemy_domain_test::dynamic` is the supported way to define a model while the program runs: from another
language's blocks (the wasm binding hosts JavaScript models with it, see [`wasm/README.md`](wasm/README.md)), from
a configuration, or from a generator. It is part of the crate, not behind a feature, because it is not a second
engine: the runtime, the story runner and `Verify` run on it, and every typed block above lowers into its spec
(`Aggregate` into an `AggregateSpec`, a view into a `ViewSpec`, ...; `ModelBuilder` wraps a `ModelSpec`). A
model built here is checked by the same `build`, and its stories run and fail with the same texts.

Values are `Val`s (any `Message`, erased), blocks are named by `Name`s, instances are `StreamRef`s, and a host
callback returns `Result<_, Fault>`: a `Fault` halts the run (`Halt::Faulted`), where a typed model could only
panic. A story is a `DynScenario` of the same steps, named by name:

```rust
use alchemy_domain_test::dynamic::{
    AggregateSpec, Check, CommandSpec, DynScenario, Fault, ModelSpec, StreamRef, Val,
};
use alchemy_domain_test::message::Message;
use alchemy_domain_test::story::Story;

/// The values the host hands over. A binding wraps its language's values;
/// here one enum stands in for them, tagged by its variant.
#[derive(Clone, Debug, PartialEq, Message)]
enum Value {
    Deposit { account: String, amount: i64 },
    Deposited { amount: i64 },
    Balance { balance: i64 },
    TooLarge,
}

fn value(val: &Val) -> Result<&Value, Fault> {
    val.downcast_ref::<Value>().ok_or_else(|| Fault::new("not a Value"))
}

let deposit = CommandSpec::new(
    "Deposit",
    // The instance it is for.
    |command: &Val| match value(command)? {
        Value::Deposit { account, .. } => Ok(account.clone()),
        other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
    },
    // Its events, or its rejection.
    |_: &Val, command: &Val, _: &_| match value(command)? {
        Value::Deposit { amount, .. } if *amount > 10_000 => Ok(Err(Val::new(Value::TooLarge))),
        Value::Deposit { amount, .. } => Ok(Ok(vec![Val::new(Value::Deposited { amount: *amount })])),
        other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
    },
    // Its reply, from the state after it.
    |state: &Val, _: &Val| Ok(state.clone()),
);
let bank = ModelSpec::new("Bank")
    .aggregate(
        AggregateSpec::new(
            "Account",
            Val::new(Value::Balance { balance: 0 }),
            |state: &mut Val, event: &Val, _: &_| {
                let Value::Deposited { amount } = value(event)? else {
                    return Err(Fault::new("not an event of Account"));
                };
                let amount = *amount;
                match state.make_mut::<Value>() {
                    Some(Value::Balance { balance }) => *balance += amount,
                    _ => return Err(Fault::new("not the state of Account")),
                }
                Ok(())
            },
        )
        .events(["Deposited"])
        .command(deposit),
    )
    .build()
    .expect("the bank is well defined");

let account = StreamRef::aggregate("Account", "a-1");
let deposit = |amount| Val::new(Value::Deposit { account: "a-1".into(), amount });
DynScenario::new()
    .when(deposit(100))
    .then(&account, [Val::new(Value::Deposited { amount: 100 })])
    .replied(Val::new(Value::Balance { balance: 100 }))
    .when(deposit(20_000))
    .rejected(Val::new(Value::TooLarge))
    .state(&account, Check::equals(Val::new(Value::Balance { balance: 100 })))
    .outcome(&Story::new(bank))
    .expect("the story passes");
```

(The same example is a doctest of `src/dynamic/mod.rs`, so it compiles.)

- Policies, sagas, queries, projections and compactions are given as factories (`PolicySpec::new(name, |r| ..)`),
  built afresh per run as typed ones are (a saga that traces and counts its own runs says so with
  `SagaSpec::observes_runs`; see "Telemetry"). A policy or a saga acts through `Effects` with `DynEffects`
  (`send_val`, `send_val_as`, `call_op`, `wait_signal`, `hold`, `defect`): the typed methods' erased forms, with `in_span` and
  `run_cause` for a host that traces its handlers itself (see "Telemetry").
- `DynStory` adds what only a host needs: `stub_operation`, `adapt_operation` and `adapt_operation_observing`
  (see "Telemetry") by `OperationRef`, and
  `dialect`, which changes how a report writes values and names steps (a `Dialect` gives `show`, `brief`, `list`,
  `group`, `ended` and `term`s, and `reused`, the language's form of a reused command id's `CommandIdReused`, which a
  `rejected` step compares; the default is `RustDialect`).
- Time moves by `ClockAt` and `Advance`, which also carry what a host could not parse (`ClockAt::Invalid`,
  `Advance::Back`, `Advance::Invalid`): such a step fails as upstream's does. A typed story's `clock(Timestamp)` and
  `advance(Duration)` cannot be wrong that way.
- A view declares the tags it may emit with `ViewSpec::events`, an aggregate those it may record with
  `AggregateSpec::events`. A view's other emission fails the story (`a policy or projection failed: DefinitionError:
  V emitted 'X', which it does not declare in events`). An aggregate's other event is a `DefinitionError: A does not
  declare event 'X'` of whatever recorded it, and nothing it recorded with it commits: the step (`When`, `Given`,
  `Rewrite` for a replacement, `Compact` for a roll-up) fails with it, and a policy or saga dies with it. A decision
  checks every instance's events before any commits. Upstream's story does not fail the step: the defect escapes
  it, and the whole story dies with the `DefinitionError` (no failure report); see `conformance/RESULTS.md`.
- A command declares what it decides, as upstream's command lists `events` and `rejects`: `CommandSpec::events` and
  `CommandSpec::rejects` (by tag), and `DecisionSpec::events` and `rejects` for a decision's command. `decide`
  answering another is judged before anything commits, and before the aggregate's own `events`: a `DefinitionError:
  Counter.decide.Add returned 'X', which Add does not declare in events` (`... in rejects`) of whatever sent the
  command, reported as an undeclared event is. A decision's answer that is not an event recorded on an instance it
  read is `ReadsVal::stray`, upstream's `UnreadRecord` (``DefinitionError: Transfer returned Sent, which is not an
  event recorded with a read instance's `record` ``), judged in its place among what it recorded. A typed command
  cannot answer what it does not declare: its rejections are its `Rejection` type, and its events its aggregate's
  `Event` type (one enum per aggregate, so the subset upstream's `events` names per command is not expressed).
- What a block takes, by tag: `ViewSourceSpec::on` (a view's handlers by tag), `ProjectionSourceSpec::on` and
  `PolicySourceSpec::on` (upstream's `on`); an event of another tag never reaches it, and a policy's or
  projection's tag that none of its sources emits refuses the model (upstream's `NoEmitter`: `Policy P: none of S
  emits 'E'`; an aggregate emits its `events`, a view its `events`, either anything when it declares none).
  `RewriteSpec::changes` lists the tags a rewrite's `event` is given (upstream's rewrite `events`, a handler per
  tag); it keeps the others, and reaches a projection only through what it takes of them (a rewrite that deletes
  reaches every consumer of its aggregate). `ProjectionHandler::follows` says, per run and source, whether the
  handler follows rewrites; a reached one that does not refuses the model as the run builds its handlers
  (`Halt::Refused` for a story). A rewrite's `event` may answer a defect (upstream's `InvalidRewrite`, a
  handler that returned nothing): the rewrite fails and nothing changes. `QuerySpec::waits_for(Wait)` declares
  what a query waits for, checked against the model.

## Running a model outside a story

A `Host` (module `host`) runs a model outside a story, driven by its embedder: a server, a REPL, a test that
is not a story. It is upstream's `InMemory` platform with its `Control`, on the runtime a story runs on and
through the same operations its steps use (a send, a schedule, a rewrite are one code path for both).

```rust
let host = Host::builder(bank())
    .adapter::<Score, _, _>(|score| async move { fraud_api(score).await })   // each external operation
    .provide(CurrentActor::System)                                          // what every call is given
    .tracer(tracer)                                                         // or meter, telemetry, continuing
    .trace_views(false)                                                     // upstream's telemetry { views }: no fold spans
    .start(Timestamp::parse("2026-01-01T00:00:00Z").unwrap())               // the clock's start (this, by default)
    .build()?;                                                              // the handlers' factories run here

let receipt = host.send_with(deposit, SendOptions::id("d-1"))?;              // Receipt { reply, commits, events }
let due = host.schedule(ExpireHold { .. }, Due::after(an_hour).id("x"))?;  // ScheduleReceipt { command_id, at }
host.unschedule(&Hold::at("h-1"), "x")?;                                    // UnscheduleError names what it was
block_on(host.settle())?;                                                   // policies, sagas, due commands run
host.state(&account); host.version(&account); host.events(&account);        // StoredEvent { seq, event }, with gaps
host.view::<AccountSummary>("a-1"); host.entries::<AccountCard>("a-1");
host.query::<AccountTotal>(input)?; host.query_page::<AccountMovements>(input, &PageOptions::new().take(10))?;
let rewritten = host.rewrite_with(&account, forget, RewriteOptions::id("forget-1"), &Caller::new())?;
host.rewritten(&rewritten)?;
host.compact::<BringForward>(&account)?;
host.start::<ExecuteTransfer>("t-1", input)?;                               // SagaExecution { saga, key }
host.signal::<ExecuteTransfer, Approval>("t-1", true)?;
block_on(host.result::<ExecuteTransfer>("t-1"));                           // waits for the run to end
host.close()?;                                                              // releases what the handlers hold
```

- **Commands.** `send` and `send_with(command, SendOptions)` take an aggregate's command or a decision's and
  answer its `Receipt` or a `SendError`: `Rejected` (the command's rejection), `CommandIdReused`, `Defect`
  (nothing in the model decides it, or a handler died) or `Faulted`. `SendOptions::id` names the command; without
  one the host derives `host:1`, `host:2`, ... (upstream draws a random one), told apart by its command as a
  named one is, so another command sent under a derived id is refused. Under an id an instance has
  accepted, a resend answers its first receipt with the events as they are now (a rewrite since changed or
  removed some), and a different command (another fingerprint) is `CommandIdReused`. A rejection is not kept,
  and a deleted instance forgets what it accepted. A decision keeps no fingerprint, as upstream's: anything sent
  under its id answers the first receipt.
- **Callers.** A `Caller` provides services over the host's own (`Caller::new().provide(CurrentActor::..)`, as a
  command's middleware would) and the span the call is made in (`within(span)`). `send_with` takes one in its
  options (`SendOptions::id(..).by(caller)`); `schedule_with`, `unschedule_with`, `query_with`,
  `rewrite_with`, `compact_with` and `start_with` take one as their last argument.
- **Time.** A host has one clock, which only its embedder moves: `now()`, `set_clock(at)` (`ClockMovedBack` for
  an earlier time), `advance(by)`, and `next_wake()`, when the next scheduled command or saga timer is due.
  Moving the clock runs nothing by itself: what fell due runs on the next `settle`. An embedder on a real clock
  sleeps until `next_wake()`, sets the clock and settles.
- **Settling.** Nothing a command causes runs until `settle().await`: the policies, saga steps and due commands
  that are ready run in the order they were queued, and the adapters' calls are awaited, until nothing is left
  to run (upstream's `drain`; `idle` is the same here). `SettleError`: `Faulted` (a host callback's fault halts the
  host, and every later operation that runs model code answers it), `DidNotSettle` (the model kept itself busy
  past the runtime's bound) or `Reentered` (an adapter settled the host from inside a settle). `block_on` runs a
  future on the calling thread for an embedder with no executor. `result::<S>(key)` waits for a run to end: it
  ends as the host settles, so await it beside `settle` (or after it).
- **What happened.** `failures()` (a policy, a projection or a compaction that failed), `deaths()` (saga runs that
  died, with their defect) and `commits()` (every stream and seq committed, in order) read upstream's `Control`.
- **Stubs.** A host has no story to answer a stub: each external operation the model calls needs an adapter,
  and a call to one without dies with a defect.
- **Rewrites** are as in "Rewrites and compactions", with `rewritten(receipt)` for upstream's `client.rewritten`.
- **Run-time models.** `DynHost` (`send_val`, `schedule_val`, `unschedule_on`, `state_on`, `version_on`,
  `events_on`, `view_on`, `entries_on`, `query_on`, `rewrite_on`, `compact_on`, `start_on`, `status_on`,
  `result_on`, `signal_on`) and `DynHostBuilder` (`adapt_operation`, `adapt_operation_observing`,
  `provide_named`) are the same host by name and `Val` for a model defined at run time: a name the model lacks is
  a `Defect`. The wasm binding's `createHost` is this host for a JavaScript model (see
  [`wasm/README.md`](wasm/README.md)).
- **What is not ported.** The Durable Objects platform; InMemory's real-clock mode (its timers fire on the
  wall clock; a host's fire when its embedder settles after moving the clock); reads with `atLeast` and
  `waitFor` (after a settle every view and projection is caught up); calls from several threads (a host is
  single-threaded, as the runtime is); the data stored the old way that Rewrite.test.ts migrates.

## Systems that are not event-sourced

Beyond upstream (which has no counterpart of any of this section), a system that is not event-sourced (a CRUD
service over SQL, a hexagonal app's ports, an HTTP API) is specified and verified through what its clients do
and observe: its commands, their replies and rejections, and its queries. It declares them with this crate's
`Command` and `Query` traits, and is run behind a `Driver` (module `driver`). The todo service
(`examples/todo`, the `todo-service` crate) keeps its todos in a map, and has no aggregate, event or projection:

```rust
pub fn todo_driver<T: TodoStore + 'static>() -> HandlerDriver<TodoApp<T>> {
    DriverBuilder::new(TodoApp::<T>::default)                          // each session a fresh app
        .command::<AddTodo>(|app, add, _| add_todo(app, add))           // Exit<Todo, AddRejection>
        .command::<CompleteTodo>(|app, complete, _| complete_todo(app, &complete))
        .command::<RemoveTodo>(|app, remove, _| remove_todo(app, &remove))
        .query::<TodoById>(|app, id, _| todo_by_id(app, &id))
        .paged_query::<Todos>(TAKE, |app, (), page, _| todos(app, page))
        .query::<TodoCounts>(|app, (), _| todo_counts(app))
        .clock(TodoApp::set_clock)                                      // a spec's clock step, and Action::at
        .build()
        .expect("each command and query has one handler")
}
```

- **Drivers.** A `Driver` starts a fresh, isolated session per run (`start`), sends a command (`send`), asks a
  query (`query`, for a page when it is paged) and may set or move the clock; each operation is a future, so a
  driver can do real I/O, and ends as an `Exit` (`Die` for a defect: no handler, a broken transport). A
  `DriverBuilder` declares one from typed handlers, sync (`command`, `query`, `paged_query`, `clock`,
  `advance`) or `async` (`command_async`, ..., `new_async` for a session that does I/O to start). Any model is a
  driver as it is: `HostDriver::new(model)` (or `HostDriver::with(|| Host::builder(model).adapter(..))`) runs
  each session on a fresh `Host`, settling after every command, so one spec holds of both.
- **Specs.** A `Spec` (module `spec`) is given/when/then over only that: `setup(c)` (must be accepted),
  `when(c)` with `replied(r)` / `rejected(r)` (typed against the last `when`, and an unasserted rejection
  fails it, as a story's does), `provide(service)`, `clock(t)` / `advance(d)`, the query steps a story has
  (`query`, `query_is`, `query_rejected`, `query_page`, `query_rows`, `query_page_is`, `query_page_rejected`),
  and `holds(name, check)`: an `async` check that reads the system through a `Probe`
  (`probe.query::<Q>(input).await?`, `probe.query_page::<Q>(input, page)`), and fails the step with its `Err`. A
  spec is a value: write it once in a function and run it on every driver (`check_on(&driver)`, `outcome_on`,
  or `run_on(..).await` on your executor). It fails as a story does, step by step, with no events section
  (`tests/todo/specs.rs`: the same specs hold of the service and of an event-sourced todo list):

```text
Query: TodoCounts(())
  expected Counts { open: 1, done: 1 }
  actual   Counts { open: 0, done: 2 }

  ✓ 1 Setup      AddTodo { id: "t-1", title: "milk" }
  ✓ 2 Setup      AddTodo { id: "t-2", title: "eggs" }
  ✓ 3 When       CompleteTodo { id: "t-1" }
  ✓ 4 Replied    Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z }
  ✓ 5 When       CompleteTodo { id: "t-1" }
  ✓ 6 Replied    Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z }
  ✗ 7 Query      TodoCounts(()): expected Counts { open: 1, done: 1 }
                                 got      Counts { open: 0, done: 2 }
    8 Holds      TheCountsAddUp
```

  `DynSpec` (module `dynamic`) is its erased face, naming commands and queries by name, for a system defined at
  run time. Either writes itself back as its steps (`Display`), each value in its `Debug` form.
- **Verifying a driver.** `Verify::driver(&driver)` runs every sequence of up to `depth` of the commands given
  (by increasing length), then seeded random walks, each on a fresh session, and looks for one that breaks an
  `invariant(name, check)` (the same `async` checks `holds` takes, checked on the fresh session and after every
  command and clock move) or "the system never dies" (a command, query or clock move that ends in a defect, or a
  handler that panics: always a failure, whatever `Deaths` says, as a death a model's sequence reaches is).
  `.conforms_to(&reference)` sends every command, and every clock move of `act(c).at(t)`, to a reference driver
  too (a `HostDriver` of the model the system is meant to behave as), asks both the probe queries given
  (`.probe::<Q>(input)`, `.probe_page::<Q>(input, page)`), and fails on the first reply, rejection or answer
  that differs, or on a reference that dies.

```rust
async fn the_counts_add_up(probe: &mut Probe<'_>) -> Result<(), String> {
    let counts = probe.query::<TodoCounts>(()).await?;  // and the todos, a page at a time: tests/todo/main.rs
    ..
}

let commands = [act(add("t-1", "milk")), act(complete("t-1")), act(remove("t-1"))];
Verify::driver(&counted_todo_service())                  // the store that miscounts a second completion
    .commands(commands.clone())
    .invariant("TheCountsAddUp", the_counts_add_up)
    .depth(3)
    .check();
Verify::driver(&counted_todo_service())
    .commands(commands)
    .depth(3)
    .walks(0, 0)
    .conforms_to(&HostDriver::new(todo_model()))
    .probe::<TodoCounts>(())
    .check();
```

  Each property broken is reported with the shortest sequence found that breaks it, as a spec to paste
  (`Breach::spec` is that `Spec`, to run): each command with what the system replied, ending with the step that
  fails against it (the invariant's `.holds(..)`, the command that died); for a divergence, with what the
  reference answered, so it passes against the reference and fails against the system (the second, above):

```text
the system answers as its reference does is broken: they answer TodoCounts(()) differently
    the system    answered Counts { open: -1, done: 2 }
    the reference answered Counts { open: 0, done: 1 }
  The shortest sequence found that breaks it (3 commands: every shorter sequence was run), as a spec, asserting what the reference answers:
    Spec::new()
        .when(AddTodo { id: "t-1", title: "milk" })
        .replied(Todo { id: "t-1", title: "milk", done: false, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .when(CompleteTodo { id: "t-1" })
        .replied(Todo { id: "t-1", title: "milk", done: true, added: 2026-01-01T00:00:00.000Z })
        .query::<TodoCounts>((), Counts { open: 0, done: 1 })

  ✓ the system never dies: checked, looked at 243 times
  ✗ the system answers as its reference does: broken, looked at 243 times
  ✓ the reference never dies: checked, looked at 243 times
  39 sequences run: every sequence of up to 3 commands, and no walks
```

  By increasing length, the first sequence found is a shortest one among those of the commands given. One a walk
  finds is shrunk before it is kept (its commands left out a half, a quarter, ... then one at a time, as long as
  what is left still breaks the same property, each try on fresh sessions), so no single command of it can go;
  the report says which (`Found::Searched`, or `Found::Walk` with the walk and its length before). The same
  seed runs the same walks and gives the same report. The last line says what was covered: the sequences run,
  the longest length run in full, the walks and their seed, and the runs it took to shrink. A sequence ends at a
  death; after a divergence it goes on against the system alone. A budget (`budget`, of sequences of up to
  `depth`) that runs out, a session that does not start, or no commands given fail it as not done.
  `DriverReport` holds each breach's `Spec`, whose values are shared, so unlike `Report` it is not `Send`.
- **A model as the reference.** A reference model in a test crate decides the service's commands as any
  aggregate does (`impl Handles<AddTodo> for TodoItem`), but cannot implement `Answers` for a query type of
  the service's crate. `ModelBuilder::query_by::<Q>(|input, ask| ..)` and
  `paged_query_by::<Q>(take, |input, page, ask| ..)` answer such a query with a closure that reads what `Ask`
  gives (`tests/todo/todo_model.rs` answers `TodoById`, `Todos` and `TodoCounts` from its aggregates'
  states). Values print as in a story's report: a `String` field's `"t-1"` is written `"t-1".into()` in Rust,
  and a `Timestamp` field as `Timestamp::parse("..").unwrap()`.

## Conventions

How to lay out a domain crate. The example domain follows them: `examples/bank` (the `bank-domain` crate) and
`examples/people` (`people-domain`), which the tests in `tests/` and `prove/tests/` run, and so does the service
that is not event-sourced, `examples/todo` (`todo-service`), with its commands and queries and no other block.

- One block per file, named `<noun>_<kind>.rs`: `account_aggregate.rs`, `deposit_money_command.rs`. The kinds are
  `_aggregate`, `_command`, `_decision`, `_view`, `_projection`, `_stream`, `_query`, `_policy`, `_saga`,
  `_rewrite`, `_compaction`, `_external` and `_model`, plus `_context` and `_rejection`, and `_driver` for the
  function that runs a system behind a driver (`todo_driver.rs`).
  The kind is in the file name only: the type is `DepositMoney`, not `DepositMoneyCommand`. Plain values
  (`balance.rs`, `address.rs`) and helpers (`ledger_store.rs`) keep plain names.
- An aggregate file holds the aggregate, its state, its event enum and its rules. Events are one enum per
  aggregate, so they live there and not with the command that records them.
- A command file holds the command, its `Handles` impl, and the rejections and reply only it returns. A rejection
  or reply several commands share gets its own file.
- An external file holds the operations of one system (`fraud_check_external.rs`), with their outputs and errors.
  A saga file holds the saga, its input, its rejection and the signals it waits on.
- A block's implementation sits in its file (`impl Policy for TransferExecution` in `transfer_execution_policy.rs`),
  unless it touches infrastructure. The adapter of an operation lives in the server crate.
- Folders are subdomains (`account/`, `transfer/`). A folder's `mod.rs` only declares its files and re-exports
  them (`pub use deposit_money_command::*;`), so a block is `account::DepositMoney` whatever file it is in.
  The model and the request context (`bank_model.rs`, `current_actor_context.rs`) sit at the crate root, and the
  crate's `lib.rs` only declares and re-exports, as a `mod.rs` does. Each domain crate declares the request
  context its handlers read (`people-domain` has its own `CurrentActor`): it depends on no other domain crate.
- The domain crate depends only on this crate and `std`. Async runtimes, HTTP, databases and payment providers
  belong to the server crate.
- One domain crate per model (bounded context). A second model is a second domain crate in the workspace; one
  server can host several.

## What is not ported

- **Most of the prover.** An aggregate's invariants and transitions are proved (see "Proving an aggregate's
  rules"). The following are not proved:
  - a model's invariants and relations, rewrites and compactions (upstream proves a rewrite breaks no rule of
    its aggregate)
  - decisions: upstream's `Prove.decision` proves that a decision keeps the rules of every aggregate it reads,
    and its own.
    That prover is not ported; it is a missing feature, not a shortcut taken in what is ported. A decision's
    command is checked by the search like any other, its own `transitions` are checked on every step that
    records (`Unproved::Decision`), and an aggregate a decision reads keeps its rules unproved
    (`Gap::Decision`). [`prove/README.md`](prove/README.md) says what porting it takes.
  - suggested invariants
  - the schema fit and the conformance of what the explorer read

  Those rules are checked.
- **Fault injection** in `Verify` (events delivered twice, saga steps run twice).
- **Blocks**: Apis, and hosting on a platform (Durable Objects, a deployed server). A model runs outside a story
  in memory: see "Running a model outside a story".
- Of the vault: the live vault (`VaultLive`, AES-256-GCM, key stores and key wraps), since a story always runs
  on the test vault. `VaultMissing` (a command carries a plain value and the model has no vault) cannot arise:
  a story always has its vault. (`Unsealed` is ported: see "Sealed values and the vault".)
- Of rewrites: a story's rewrite step does not call `rewritten`: a failure taking the rewrite fails the step first.
- Of upstream's definition checks (DefinitionError.ts), those with nothing to check here: of schemas and JSON
  forms (`InvalidInitial`, `InitialNotJson`, `NoJsonForm`, `PagedWithoutSuccess`, `MissingInitial`: a state, a
  row or an event is a Rust type or a JSON value, never a Schema; a view without `initial` keeps no state), of key
  schemas (`MissingKeyOf`, `WriterKeyMismatch`: keys are strings), of decoding by tag (`DuplicateEventTag`,
  `UnknownEvent`: nothing is decoded by its tag, a value carries its type), of names a JavaScript class reserves
  (`ReservedMember`, `ReservedOperation`), and of what is not ported (Apis, CLIs and MCP tools: `UnroutedCommand`,
  `UnknownRequestContext`, `UnvalidatedRead`, `ToolNameTooLong`, `DuplicateTool`, `ReservedFlag`,
  `DuplicateFlag`, `DuplicateCommand`, `MissingGroup`; platforms and workflow engines: `DecisionsUnsupported`,
  `MissingWorkflowEngine`, `ModelHostedTwice`; versions: `NewerGeneration`; lazy views:
  `LazyViewNeedsOneSource`). The others are ported, at build where upstream checks at build (`DuplicateName`,
  `DuplicateDefinition`, `UnknownSource`, `ConsumesItself`, `NoEmitter`, `UnknownStream`, `TwoWriters`,
  `ImplementedTwice`, `UnknownRead`, `UnknownAggregate`, `UnknownWait`, `NotInModel`; `MissingRewriteHandler`
  as a run builds its handlers) and as a defect where upstream dies (`UndeclaredDecision`, `UnreadRecord`,
  `UndeclaredEvent`, `UndeclaredEmit`, `UnlistedRewrite`, `InvalidRewrite`, `ForeignAppend`). Two are about a
  JavaScript definition's shape, and the binding has them: `UnmatchedRoute` as `defineModel` reads the view (a
  typed view's routes are values its `key_of` answers, not handler maps), and `UnhandledCommand` when the command
  is sent (a typed aggregate decides each command it lists by its `Decides` impl); a `decide` the binding cannot
  call faults the run, as one that throws does, where upstream's dies.
- Of rewrites' reach: a typed rewrite names no tags (its `event` is given every event, as a typed view or
  projection takes every event of its source), so it reaches every projection built from its aggregate, and a
  typed projection that does not follow it refuses the model even where upstream, whose rewrite names the tags
  it changes and whose projection the tags it takes, would build. A `Rewrites` impl that changes nothing
  follows it. A model defined at run time names both (`RewriteSpec::changes`, `ProjectionSourceSpec::on`), and
  reaches as upstream does.
- Of stories: the steps `Probe` and `Loose`, internal to upstream's `Verify` (Verify/internal/Histories.ts replays
  a found history with them: `Probe` reads the model mid-story, `Loose` lets a later command be rejected with no
  step saying so); the port's `Verify` checks its runs itself and replays nothing through a story. `Story.make`'s
  `host` (an AI process hosted beside the model): AI blocks are not ported.
- Of a model's relations (`Domain.Relation`), their proof (Relations.ts, `Verify.model`). A relation is
  ported as a rule `Verify` checks, as upstream's search does (ModelSearch.ts `everywhere` checks it over every
  choice of distinct instances), and stands `Checked` at best (`Unproved::Relation`). Of the options a model is hosted with
  (`Model.layer`): `legacyData` (Durable Objects class names) and `lazy` (views a deploy fills as they are read)
  are about platforms and deploys; `telemetry: { views }` is `HostBuilder::trace_views`.
- Of decisions: `TwoPhase` (TwoPhase.ts), the two-phase commit a decision takes across instances that each keep
  their own storage. Upstream uses it only in its Durable Objects platform (DurableObjects.ts), which is not
  ported; a story, the runtime and a `Host` commit a decision's events in one step, in one memory, as upstream's
  in-memory platform does. No suite of conformance/suites.mjs (story or verify, 34 files) names it, nor does any
  file beside them.
- Of queries: `atLeast` (a story's reads are always caught up; `waitsFor` is declared and checked, and waits for
  nothing), middleware (a story provides who asks as a service), and the wire round trip of the answer (types are
  the schema).
- Of projections: upstream's `Options` (Projection.ts), which change how one runs, never what it means.
  `version` reruns a projection over history when its deployed store outlives a change to it (Kernel.ts
  `versionOf`, `generationOf`); a story and a `Host` build every store afresh and project all history into it, so
  no store is ever at another version. `batch` hands the handler up to `size` inputs of one key at once. In
  upstream's story (manual `InMemory`, InMemory.ts `process`) `wait` never applies: a probe with `size: 100`
  saw a `given` of three events reach the handler as one batch of 3, and each event a `when` commits as a batch
  of 1, two events of one command included (sizes `[3, 1, 1, 1]`). The runtime hands every input over as its
  event commits, so a story differs only in the `given`, which it hands over one input at a time. Porting it
  takes a handler over a batch, which may mix sources, where the typed API has one `Projects<S>` impl per
  source. For a handler that takes a batch's inputs in turn it changes only how often the handler runs and its
  telemetry (`domain.batch`, `domain.correlation_ids`): the conformance shim hands a Layer with `batch` (the
  cloudflare example's `Ledger`, `size: 100`, which writes a batch in one round-trip) one input at a time, and
  its stories pass. And `caughtUp`.
- Of streams: reads through an Api (`peek`, `watch`, `events`, `list` and their `validate`), and a key type a
  writer must share (keys are strings here).
- Of telemetry: the spans of what is not ported (an Api's reads and the trace a live read carries to the server,
  `Domain.rewritten`); batches of several inputs (each projection input is a batch of one, so
  `domain.correlation_id` is always set and `domain.batch` is 1); a span per replay of a saga run (a run is one
  span here, across its waits, where upstream's workflow replays it); the folds of a rewrite's rebuild of the
  views. A run that died counts `defect` in `domain.runs`,
  where upstream's reads only a failure's tag and counts `ok`; a policy's or saga's run interrupted when the story
  ends is not counted. No exporter: a `Tracer` and a `Meter` are where an OpenTelemetry SDK plugs in.

## Beyond upstream

Upstream specifies and verifies event-sourced models only. This crate adds, with no counterpart there (see
"Systems that are not event-sourced"):

- `Driver`, `DriverBuilder` and `HostDriver` (module `driver`): any system behind a black-box boundary, a model
  run on a host among them.
- `Spec` and `DynSpec` (module `spec`), with its `holds` step and `Probe`: given/when/then over a driver.
- `Verify::driver`: invariants read through queries, "the system never dies", and conformance to a reference
  driver (`conforms_to`, `probe`), each broken property reported with the shortest sequence found, as a spec,
  a walk's shrunk first.
- `ModelBuilder::query_by` and `paged_query_by`: a model answering a query declared in another crate.

## Notes

- The crate's one dependency is `alchemy-domain-derive` (feature `derive`, on by default), a proc-macro crate
  that itself has none; without it, implement `Message` by hand (`tag`, and `seal`/`unsealed`, which hand
  each field on to the same methods, or do nothing for a value that holds nothing sealed). Proofs need the
  separate `alchemy-domain-prove` crate, which needs z3.
- The runtime, the story runner and `Verify` run on one erased layer, `alchemy_domain_test::dynamic` (see
  "Models defined at run time").
- Messages (events, commands, states, rejections, replies, inputs and outputs) derive
  `Clone, Debug, PartialEq, Message`: a story compares them with `==`, prints them with `{:?}`, and names them
  by their tag, which `#[derive(Message)]` makes an enum's variant or a struct's name. The standard library's
  types are messages too, tagged by their type (`String`, `Vec`, `BTreeMap`, `()`) or variant (`Some`, `Ok`).
  Every field of a derived message is a message, so the runtime finds the sealed values it holds.
- Where the TypeScript original matches a state or a call's arguments field by field, pass a pattern (`Matches`)
  or a closure: `state_is(&account, |state| state.balance == 70)`, `call(|score: &Score| score.amount == 2000)`.
- The runtime is single-threaded and needs no async executor: `check()` runs on the calling thread. Use
  `scenario.run().await` under your own executor when an adapter needs its reactor.
