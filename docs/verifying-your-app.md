Up: [README.md](../README.md)

## Verifying Your App

Two copy-pasteable `tests/verify.rs` recipes — one for an **event-sourced domain** (`bank`-style) and one for a **non-event-sourced / SQL / HTTP app** (`todo`-style). See `alchemy_domain_test::verify` rustdoc for full API details.

### Quick Picker

| Goal | Feature | Entry point |
| --- | --- | --- |
| Every command on an `Aggregate` | `proptest` | `proptest::check_all_commands::<A, _>(states)` |
| Single aggregate command | `proptest` | `proptest::check_aggregate` / `check_aggregate_with_context` |
| Multi-aggregate `Decision` | `proptest` | `proptest::check_decision::<D, _>(...)` |
| Event `Rewrite` / `Compaction` | `proptest` | `proptest::check_rewrite::<R, _>(...)` / `check_compaction::<C, _>(states)` |
| Multi-step workflows / policies / sagas | `proptest` | `verify.proptest().check(stateful_traces(...))` |
| Non-event-sourced / DB conformance | `proptest` | `Verify::driver(&app).conforms_to(&ref_app).proptest().check_with(..., \|fut\| rt.block_on(fut))` |
| Coverage-guided fuzzing | `bolero` | `verify.bolero()` / `bolero::all_commands::<A>()` |
| Exhaustive formal proof | *(none)* | `#[cfg(kani)] alchemy_domain_test::verify::kani::prove_all_commands::<A>()` |

`check_*` helpers honor `PROPTEST_*` env vars (with no on-disk regression files) and panic with a pasteable `Story`; use `run_*` or `verify.proptest().cases(n).run(...)` for custom `Config` or `Result` handling.

### Recipe 1 — Event-Sourced App (`bank`-style)

Combine **inductive single-step checks** (aggregates, decisions, rewrites, compactions from arbitrary valid states) with **stateful multi-step traces** (`TraceModel` + `stateful_traces`) for policies, sagas, and projections:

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

// 1. Inductive single-step checks (use `check_all_commands::<A, _>` when all commands impl `Arbitrary`).
let cmd = (0u32..=500_000).prop_map(|amount| WithdrawMoney {
    account_id: "a-1".into(),
    amount: Cents::new(amount),
});
let actor = prop_oneof![
    Just(CurrentActor::Customer("sam".into())),
    Just(CurrentActor::Agent("a-1".into())),
];
check_aggregate_with_context::<Account, WithdrawMoney, _>((valid_account_state(), cmd, actor));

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
check_compaction::<BringForward, _>(valid_account_state());

// 2. Stateful multi-step traces.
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

### Recipe 2 — Non-Event-Sourced / DB App (`todo`-style)

Verify a SQL/HTTP/CRUD service by **differential conformance** against an in-memory reference model. For async drivers (Tokio / `sqlx`), create one `tokio::runtime::Runtime` outside the loop, pass `|fut| rt.block_on(fut)` to `.check_with(...)`, and clean up pools/schemas in `App::stop`:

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

See [tests/proptest_verifier.rs](../tests/proptest_verifier.rs) and [tests/bolero_verifier.rs](../tests/bolero_verifier.rs) for complete working harnesses.
