Up: [README.md](../README.md)

## Verifying Your App

Two copy-pasteable `tests/verify.rs` recipes — one for an **event-sourced domain** (`bank`-style) and one for a **non-event-sourced / SQL / HTTP app** (`todo`-style).

### Quick Picker

| What you want to verify | Feature | Entry point | What it catches |
| --- | --- | --- | --- |
| Every command on an `Aggregate` | `proptest` | `proptest::check_all_commands::<A, _>(states)` | Broken invariants, invalid transitions, unsealed secrets, panics/overflows — **and fails to compile** if a new command in `A::Commands` isn't covered |
| Single aggregate command | `proptest` | `proptest::check_aggregate` / `check_aggregate_with_context` | Targeted shrinking for one command without `Arbitrary` on every command |
| Multi-aggregate `Decision` | `proptest` | `proptest::check_decision::<D, _>(...)` | Cross-aggregate invariant/transition bugs (e.g. transfers losing money) |
| Event `Rewrite` | `proptest` | `proptest::check_rewrite::<R, _>(...)` | Rewrites mutating outside `CHANGES`/`DELETES`, unsealed events, broken invariants |
| State `Compaction` | `proptest` | `proptest::check_compaction::<C, _>(states)` | Lossy roll-ups (`after != before`), unsealed events, broken invariants |
| Multi-step workflows / policies / sagas | `proptest` | `verify.proptest().check(stateful_traces(...))` | Cross-step bugs; shrinks to a pasteable `Story::new()...` |
| Non-event-sourced / DB app conformance | `proptest` | `Verify::driver(&app).conforms_to(&ref_app).proptest().check_with(..., \|fut\| rt.block_on(fut))` | Replies, rejections, or queries diverging from an in-memory reference under real SQL/HTTP |
| Coverage-guided fuzzing | `bolero` | `verify.bolero()` / `bolero::all_commands::<A>()` | Same harnesses run under `cargo test`, `libFuzzer`, or `kani` |
| Exhaustive formal proof | *(none)* | `#[cfg(kani)] alchemy_domain_test::verify::kani::prove_all_commands::<A>()` | Mathematical proof over all bounded inputs under `cargo kani` |

> **Convention:** `check_*` functions use `default_config()` (`proptest`'s `Config::default()`, so `PROPTEST_CASES` and other `PROPTEST_*` env vars work automatically, with no on-disk regression files) and panic with a formatted, pasteable `Story` counterexample on failure. When you want custom case counts or `Result` handling, use `verify.proptest().cases(256).run(...)` or the `run_*` counterparts (`run_all_commands`, `run_decision`, `run_rewrite`, `run_compaction`).

---

### Setup (`Cargo.toml`)

```toml
[dev-dependencies]
# Fast local iteration + shrinking counterexamples:
alchemy-domain-test = { version = "0.1", features = ["proptest"] }
proptest = "1"

# Optional: add "bolero" if you also want libFuzzer / Kani from the same harness:
# alchemy-domain-test = { version = "0.1", features = ["proptest", "bolero"] }
# bolero = "0.13"
```

---

### Recipe 1 — Event-Sourced App (`bank`-style)

Use **two layers**:
1. **Inductive single-step checks** (`check_all_commands`, `check_decision`, `check_rewrite`, `check_compaction`) hammer every command and maintenance operation from arbitrary valid states — catching arithmetic overflows, edge-case guards, and lossy compactions in milliseconds.
2. **Stateful multi-step traces** (`TraceModel` + `stateful_traces`) exercise workflows, policies, sagas, and projections over sequences of live IDs, shrinking any failure to a minimal `Story`.

```rust
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::Action;
use alchemy_domain_test::verify::proptest::{
    TraceModel, check_aggregate_with_context, check_compaction, check_rewrite, stateful_traces,
};
use bank_domain::{
    Account, AccountEvent, AccountState, BringForward, Cents, CloseAccount, CurrentActor,
    DAILY_LIMIT, DepositMoney, ForgetOwner, Open, OpenAccount, Refund, Refunded, Score, Scored,
    Today, WithdrawMoney, bank,
};
use proptest::prelude::*;

fn valid_account_state() -> impl Strategy<Value = AccountState> {
    let open = (0i64..=1_000_000, 0i64..=DAILY_LIMIT, any::<bool>(), any::<Timestamp>())
        .prop_map(|(balance, withdrawn, frozen, day)| {
            AccountState::Open(Open {
                customer_id: "sam".into(),
                owner: "sam".into(),
                balance,
                frozen: frozen.then(|| "kyc".into()),
                today: Today { day: day.start_of_day(), withdrawn },
            })
        });
    prop_oneof![Just(AccountState::Unopened), open, Just(AccountState::Closed)]
}

// 1. Inductive single-step check on an aggregate command (use `check_all_commands::<A, _>`
//    when every command in `A::Commands` implements `Arbitrary`).
let cmd = (0u32..=500_000).prop_map(|amount| WithdrawMoney {
    account_id: "a-1".into(),
    amount: Cents::new(amount),
});
let actor = prop_oneof![
    Just(CurrentActor::Customer("sam".into())),
    Just(CurrentActor::Agent("a-1".into())),
];
check_aggregate_with_context::<Account, WithdrawMoney, _>((valid_account_state(), cmd, actor));

// 2. Event Rewrite (preserves invariants and respects `CHANGES` / `DELETES`).
let rewrite_history = (0u32..=100_000).prop_map(|amount| {
    let events = vec![
        AccountEvent::AccountOpened {
            customer_id: "sam".into(),
            owner: "sam".into(),
            tax_id: Redacted::new("tax-sam".into()),
        },
        AccountEvent::MoneyDeposited {
            amount: Cents::new(amount),
            balance_after: i64::from(amount),
        },
    ];
    (ForgetOwner { customer_id: "sam".into() }, events)
});
check_rewrite::<ForgetOwner, _>(rewrite_history);

// 3. Compaction (proves `rollup` is lossless: `after == before`).
check_compaction::<BringForward, _>(valid_account_state());

// 4. Stateful multi-step traces (exercises policies, sagas, projections, queries).
#[derive(Clone, Debug, Default)]
struct BankTrace {
    open_accounts: Vec<String>,
    next_id: usize,
}

#[derive(Clone, Debug)]
enum BankStep {
    Open,
    Deposit { idx: usize, amount: u32 },
    Withdraw { idx: usize, amount: u32 },
    Close { idx: usize },
}

impl TraceModel for BankTrace {
    type Step = BankStep;

    fn next_step(&self) -> Option<BoxedStrategy<Self::Step>> {
        let mut choices: Vec<BoxedStrategy<BankStep>> = vec![Just(BankStep::Open).boxed()];
        if !self.open_accounts.is_empty() {
            let len = self.open_accounts.len();
            choices.push(
                (0..len, 0u32..=150_000)
                    .prop_map(|(idx, amount)| BankStep::Deposit { idx, amount })
                    .boxed(),
            );
            choices.push(
                (0..len, 0u32..=150_000)
                    .prop_map(|(idx, amount)| BankStep::Withdraw { idx, amount })
                    .boxed(),
            );
            choices.push((0..len).prop_map(|idx| BankStep::Close { idx }).boxed());
        }
        Some(proptest::strategy::Union::new(choices).boxed())
    }

    fn step(&mut self, step: Self::Step) -> Action {
        match step {
            BankStep::Open => {
                self.next_id += 1;
                let id = format!("a-{}", self.next_id);
                self.open_accounts.push(id.clone());
                act(OpenAccount {
                    account_id: id,
                    owner: "sam".into(),
                    tax_id: Redacted::new("tax-sam".into()),
                })
            }
            BankStep::Deposit { idx, amount } => act(DepositMoney {
                account_id: self.open_accounts[idx].clone(),
                amount: Cents::new(amount),
            }),
            BankStep::Withdraw { idx, amount } => act(WithdrawMoney {
                account_id: self.open_accounts[idx].clone(),
                amount: Cents::new(amount),
            }),
            BankStep::Close { idx } => {
                let id = self.open_accounts.remove(idx);
                act(CloseAccount { account_id: id })
            }
        }
    }
}

let driver = InMemory::new(bank().expect("bank model")).stub::<Score>().stub::<Refund>();
Verify::new(&driver)
    .provide(CurrentActor::Customer("sam".into()))
    .answers::<Score>([Ok(Scored { risk: 0.1 }), Ok(Scored { risk: 0.95 })])
    .answers::<Refund>([Ok(Refunded { refund_id: "re-1".into() })])
    .proptest()
    .cases(32)
    .check(stateful_traces(BankTrace::default(), 6));
```

#### Upgrading a critical aggregate to `bolero` or `kani`

- **Bolero** (runs in `cargo test`, `cargo bolero test --engine libfuzzer`, or `--engine kani`):
  ```text
  bolero::check!()
      .with_generator(alchemy_domain_test::verify::bolero::all_commands_with::<Account, _>(valid_states()))
      .for_each(alchemy_domain_test::verify::bolero::StepOutcome::assert_ok);
  ```
- **Kani** (zero extra crate dependencies — compiled only under `cargo kani`):
  ```text
  #[cfg(kani)]
  #[kani::proof]
  fn prove_account_all_commands() {
      alchemy_domain_test::verify::kani::prove_all_commands::<Account>();
  }
  ```

---

### Recipe 2 — Non-Event-Sourced / DB App (`todo`-style)

When your app is CRUD over SQL, an HTTP service, or a hexagonal app with ports (no aggregates or events), verify it by **differential conformance** against a tiny in-memory reference (`InMemory` model or reference `AppDriver`):

1. Pair your real `AppDriver<SqlTodoApp>` with a reference `InMemory` (or in-memory `AppDriver`).
2. Add `.probe(Query, input)` for every read endpoint you want checked after every step.
3. Drive both with `stateful_traces(...)`.
4. For async drivers (Tokio / `sqlx` / `reqwest`), create **one** `tokio::runtime::Runtime` outside the proptest loop and pass `|fut| rt.block_on(fut)` to `.check_with(...)`.

```rust
use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::Action;
use alchemy_domain_test::verify::proptest::{TraceModel, stateful_traces};
use proptest::prelude::*;
use todo_service::{
    AddTodo, CompleteTodo, RemoveTodo, Storage, TodoApp, TodoCounts, Todos, todo_model,
};

#[derive(Clone, Debug, Default)]
struct TodoTrace {
    next_id: usize,
    existing: Vec<String>,
}

#[derive(Clone, Debug)]
enum TodoStep {
    Add { title: String },
    Complete { idx: usize },
    Remove { idx: usize },
}

impl TraceModel for TodoTrace {
    type Step = TodoStep;

    fn next_step(&self) -> Option<BoxedStrategy<Self::Step>> {
        let mut choices: Vec<BoxedStrategy<TodoStep>> = vec![
            prop_oneof![Just(String::new()), Just("buy milk".into()), Just("ship crate".into())]
                .prop_map(|title| TodoStep::Add { title })
                .boxed(),
        ];
        if !self.existing.is_empty() {
            let len = self.existing.len();
            choices.push((0..len).prop_map(|idx| TodoStep::Complete { idx }).boxed());
            choices.push((0..len).prop_map(|idx| TodoStep::Remove { idx }).boxed());
        }
        Some(proptest::strategy::Union::new(choices).boxed())
    }

    fn step(&mut self, step: Self::Step) -> Action {
        match step {
            TodoStep::Add { title } => {
                self.next_id += 1;
                let id = format!("t-{}", self.next_id);
                self.existing.push(id.clone());
                act(AddTodo { id, title })
            }
            TodoStep::Complete { idx } => act(CompleteTodo { id: self.existing[idx].clone() }),
            TodoStep::Remove { idx } => {
                let id = self.existing.remove(idx);
                act(RemoveTodo { id })
            }
        }
    }
}

let app = AppDriver::<TodoApp>::new(Storage::Table);
let reference = InMemory::new(todo_model().expect("todo reference model"));

Verify::driver(&app)
    .conforms_to(&reference)
    .probe(Todos, ())
    .probe(TodoCounts, ())
    .proptest()
    .cases(32)
    .check(stateful_traces(TodoTrace::default(), 6));
```

For real **Tokio / `sqlx`** drivers, reuse one runtime across all traces and implement `App::start` (fresh DB/schema) and `App::stop` (close pool / drop schema):

```text
let rt = tokio::runtime::Runtime::new()?;
Verify::driver(&sql_app)
    .conforms_to(&reference)
    .probe(Todos, ())
    .probe(TodoCounts, ())
    .proptest()
    .check_with(stateful_traces(TodoTrace::default(), 8), |fut| rt.block_on(fut));
```

---

### Turning a Failure Into a Regression Test

Both single-step checks (`StepViolation`) and trace runners (`NotVerified`) print a `Story::new()...` snippet directly in the test failure output:

- **Trace failure:** paste the printed `Story::new()...` straight into a `#[test]` and call `.check_on(&driver)` — it reproduces the exact minimal sequence that diverged or broke a rule.
- **Single-step failure:** shows the exact `.clock(...)`, starting state (`// from ...`), `.when(Command { ... })`, and broken rule or panic message.

For working, tested examples in this repository, see [tests/proptest_verifier.rs](../tests/proptest_verifier.rs) and [tests/bolero_verifier.rs](../tests/bolero_verifier.rs).
