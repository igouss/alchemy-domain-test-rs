//! Unified fuzzing / property-testing / Kani-ready verification examples using
//! `feature = "bolero"` on both an event-sourced domain (`bank-domain`) and a
//! non-event-sourced CRUD app (`todo-service`).

use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::Action;
use alchemy_domain_test::verify::bolero::{
    StepOutcome, TraceModel, all_commands_with, check_aggregate_with_context, check_compaction,
    check_rewrite, stateful_traces,
};
use bank_domain::{
    Account, AccountEvent, AccountState, BringForward, Cents, CloseAccount, CurrentActor,
    DAILY_LIMIT, DepositMoney, ForgetOwner, FreezeAccount, Open, OpenAccount, Refund, Refunded,
    Score, Scored, Today, WithdrawMoney, bank,
};
use bolero::{TypeGenerator, ValueGenerator};
use todo_service::{
    AddTodo, CompleteTodo, RemoveTodo, Storage, TodoApp, TodoCounts, Todos, todo_model,
};

#[derive(Debug, TypeGenerator)]
enum BankStep {
    Open(bool),
    Deposit { second: bool, amount: u32 },
    Withdraw { second: bool, amount: u32 },
    Freeze(bool),
    Close(bool),
}

impl BankStep {
    fn into_action(self) -> alchemy_domain_test::verify::Action {
        let id = |second: bool| if second { "a-2" } else { "a-1" }.to_string();
        match self {
            BankStep::Open(second) => act(OpenAccount {
                account_id: id(second),
                owner: "sam".into(),
                tax_id: Redacted::new("tax-sam".into()),
            }),
            BankStep::Deposit { second, amount } => {
                act(DepositMoney { account_id: id(second), amount: Cents::new(amount % 200_000) })
            }
            BankStep::Withdraw { second, amount } => {
                act(WithdrawMoney { account_id: id(second), amount: Cents::new(amount % 200_000) })
            }
            BankStep::Freeze(second) => {
                act(FreezeAccount { account_id: id(second), reason: "review".into() })
            }
            BankStep::Close(second) => act(CloseAccount { account_id: id(second) }),
        }
    }
}

#[derive(Debug, TypeGenerator)]
enum TodoStep {
    Add { slot: u8, empty_title: bool },
    Complete(u8),
    Remove(u8),
}

impl TodoStep {
    fn into_action(self) -> alchemy_domain_test::verify::Action {
        let id = |slot: u8| format!("t-{}", slot % 3);
        match self {
            TodoStep::Add { slot, empty_title } => act(AddTodo {
                id: id(slot),
                title: if empty_title { String::new() } else { "task".into() },
            }),
            TodoStep::Complete(slot) => act(CompleteTodo { id: id(slot) }),
            TodoStep::Remove(slot) => act(RemoveTodo { id: id(slot) }),
        }
    }
}

#[derive(Debug, TypeGenerator)]
struct WithdrawCase {
    variant: u8,
    balance: u32,
    withdrawn: u32,
    frozen: bool,
    amount: u32,
    actor: u8,
    day: Timestamp,
    now: Timestamp,
}

#[test]
fn bolero_verifies_generated_bank_traces() {
    let model = bank().expect("bank model builds");
    let driver = InMemory::new(model).stub::<Score>().stub::<Refund>();
    let verify = Verify::new(&driver)
        .provide(CurrentActor::Customer("sam".into()))
        .answers::<Score>([Ok(Scored { risk: 0.1 }), Ok(Scored { risk: 0.95 })])
        .answers::<Refund>([Ok(Refunded { refund_id: "re-1".into() })]);

    let runner = verify.bolero();
    bolero::check!().with_type::<Vec<BankStep>>().for_each(|steps| {
        let actions = steps.iter().take(8).map(|step| match step {
            BankStep::Open(s) => BankStep::Open(*s).into_action(),
            BankStep::Deposit { second, amount } => {
                BankStep::Deposit { second: *second, amount: *amount }.into_action()
            }
            BankStep::Withdraw { second, amount } => {
                BankStep::Withdraw { second: *second, amount: *amount }.into_action()
            }
            BankStep::Freeze(s) => BankStep::Freeze(*s).into_action(),
            BankStep::Close(s) => BankStep::Close(*s).into_action(),
        });
        runner.check_trace(actions);
    });
}

#[test]
fn bolero_inductively_checks_account_withdraw_step() {
    bolero::check!().with_type::<WithdrawCase>().for_each(|case| {
        let state = match case.variant % 3 {
            0 => AccountState::Unopened,
            1 => AccountState::Open(Open {
                customer_id: "sam".into(),
                owner: "sam".into(),
                balance: i64::from(case.balance),
                frozen: case.frozen.then(|| "kyc".into()),
                today: Today {
                    day: case.day.start_of_day(),
                    withdrawn: i64::from(case.withdrawn) % (DAILY_LIMIT + 1),
                },
            }),
            _ => AccountState::Closed,
        };
        let cmd = WithdrawMoney { account_id: "a-1".into(), amount: Cents::new(case.amount) };
        let actor = match case.actor % 3 {
            0 => CurrentActor::Customer("sam".into()),
            1 => CurrentActor::Customer("other".into()),
            _ => CurrentActor::Agent("a-1".into()),
        };
        check_aggregate_with_context::<Account, WithdrawMoney>(&state, &cmd, &actor, case.now);
    });
}

#[test]
fn bolero_verifies_todo_app_conformance_to_model() {
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    let reference = InMemory::new(todo_model().expect("todo model builds"));
    let verify =
        Verify::driver(&app).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());

    let runner = verify.bolero();
    bolero::check!().with_type::<Vec<TodoStep>>().for_each(|steps| {
        let actions = steps.iter().take(8).map(|step| match step {
            TodoStep::Add { slot, empty_title } => {
                TodoStep::Add { slot: *slot, empty_title: *empty_title }.into_action()
            }
            TodoStep::Complete(s) => TodoStep::Complete(*s).into_action(),
            TodoStep::Remove(s) => TodoStep::Remove(*s).into_action(),
        });
        runner.check_trace(actions);
    });
}

#[derive(Clone, Debug, Default, PartialEq, Message, TypeGenerator)]
struct PointsState {
    total: u16,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum PointsEvent {
    Added(u8),
    Cleared,
}

#[derive(Clone, Debug, PartialEq, Message, Command, TypeGenerator)]
struct AddPoints {
    delta: u8,
}

#[derive(Clone, Debug, PartialEq, Message, Command, TypeGenerator)]
struct ClearPoints;

#[derive(Debug, Block)]
struct PointsLedger;

impl Aggregate for PointsLedger {
    type State = PointsState;
    type Event = PointsEvent;
    type Commands = (AddPoints, ClearPoints);

    fn evolve(state: PointsState, event: &PointsEvent, _: &Envelope<'_>) -> PointsState {
        match event {
            PointsEvent::Added(delta) => {
                PointsState { total: state.total.saturating_add(u16::from(*delta)) }
            }
            PointsEvent::Cleared => PointsState { total: 0 },
        }
    }

    fn invariants() -> Vec<Invariant<PointsState>> {
        vec![Invariant::new("Capped", rule!(|s| s.total <= 1_000))]
    }
}

impl Handles<AddPoints> for PointsLedger {
    fn target(_: &AddPoints) -> String {
        "p-1".into()
    }

    fn decide(
        state: &PointsState,
        cmd: &AddPoints,
        _: &Cx<'_>,
    ) -> Result<Vec<PointsEvent>, std::convert::Infallible> {
        if state.total.saturating_add(u16::from(cmd.delta)) <= 1_000 {
            Ok(vec![PointsEvent::Added(cmd.delta)])
        } else {
            Ok(Vec::new())
        }
    }
}

impl Handles<ClearPoints> for PointsLedger {
    fn target(_: &ClearPoints) -> String {
        "p-1".into()
    }

    fn decide(
        _: &PointsState,
        _: &ClearPoints,
        _: &Cx<'_>,
    ) -> Result<Vec<PointsEvent>, std::convert::Infallible> {
        Ok(vec![PointsEvent::Cleared])
    }
}

#[test]
fn bolero_all_commands_verifies_every_declared_command() {
    let valid_states = bolero::generator::produce::<u16>()
        .with()
        .bounds(0..=1_000)
        .map_gen(|total| PointsState { total });

    bolero::check!()
        .with_generator(all_commands_with::<PointsLedger, _>(valid_states))
        .for_each(StepOutcome::assert_ok);
}

#[test]
fn bolero_runs_traces_with_custom_async_executor() {
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    let reference = InMemory::new(todo_model().expect("todo model builds"));
    let verify =
        Verify::driver(&app).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());

    let runner = verify.bolero();
    bolero::check!().with_type::<Vec<TodoStep>>().for_each(|steps| {
        let actions = steps.iter().take(4).map(|step| match step {
            TodoStep::Add { slot, empty_title } => {
                TodoStep::Add { slot: *slot, empty_title: *empty_title }.into_action()
            }
            TodoStep::Complete(s) => TodoStep::Complete(*s).into_action(),
            TodoStep::Remove(s) => TodoStep::Remove(*s).into_action(),
        });
        runner.check_trace_with(actions, |mut fut| {
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            match fut.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(out) => out,
                std::task::Poll::Pending => panic!("in-memory future yielded Pending"),
            }
        });
    });
}

#[derive(Clone, Debug, Default)]
struct BoleroTodoModel {
    next_id: usize,
    existing: Vec<String>,
}

impl TraceModel for BoleroTodoModel {
    fn next_action<D: bolero::Driver>(&mut self, driver: &mut D) -> Option<Action> {
        let kind = if self.existing.is_empty() {
            0u8
        } else {
            bolero::generator::produce::<u8>().with().bounds(0..3).generate(driver)?
        };
        match kind {
            0 => {
                self.next_id += 1;
                let id = format!("t-{}", self.next_id);
                self.existing.push(id.clone());
                Some(act(AddTodo { id, title: "task".into() }))
            }
            1 => {
                let idx = bolero::generator::produce::<usize>()
                    .with()
                    .bounds(0..self.existing.len())
                    .generate(driver)?;
                Some(act(CompleteTodo { id: self.existing[idx].clone() }))
            }
            _ => {
                let idx = bolero::generator::produce::<usize>()
                    .with()
                    .bounds(0..self.existing.len())
                    .generate(driver)?;
                let id = self.existing.remove(idx);
                Some(act(RemoveTodo { id }))
            }
        }
    }
}

#[test]
fn bolero_stateful_traces_verifies_todo_app() {
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    let reference = InMemory::new(todo_model().expect("todo model builds"));
    let verify =
        Verify::driver(&app).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());

    let runner = verify.bolero();
    bolero::check!()
        .with_generator(stateful_traces(BoleroTodoModel::default(), 6))
        .for_each(|actions| runner.check_trace(actions));
}

#[test]
fn bolero_checks_bank_compaction_and_rewrite() {
    bolero::check!().with_type::<(u32, u32, bool, Timestamp, u64, Timestamp)>().for_each(
        |&(balance, withdrawn, frozen, day, version, now)| {
            let state = AccountState::Open(Open {
                customer_id: "sam".into(),
                owner: "sam".into(),
                balance: i64::from(balance),
                frozen: frozen.then(|| "kyc".into()),
                today: Today {
                    day: day.start_of_day(),
                    withdrawn: i64::from(withdrawn) % (DAILY_LIMIT + 1),
                },
            });
            check_compaction::<BringForward>(&state, "a-1", version, now);

            let history = vec![
                AccountEvent::AccountOpened {
                    customer_id: "sam".into(),
                    owner: "sam".into(),
                    tax_id: Redacted::new("tax-sam".into()),
                },
                AccountEvent::MoneyDeposited {
                    amount: Cents::new(balance),
                    balance_after: i64::from(balance),
                },
            ];
            check_rewrite(&ForgetOwner { customer_id: "sam".into() }, "a-1", &history, now);
        },
    );
}
