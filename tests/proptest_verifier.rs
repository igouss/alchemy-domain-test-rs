//! Property-based verification examples using `feature = "proptest"` on both
//! an event-sourced domain (`bank-domain`) and a non-event-sourced CRUD app
//! (`todo-service`).

use alchemy_domain_test::driver::AppDriver;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::proptest::{
    InductiveFailure, ProptestFailure, TraceModel, check_aggregate_with_context,
    check_all_commands, check_compaction, check_rewrite, default_config, run_all_commands,
    stateful_traces,
};
use alchemy_domain_test::verify::{Action, RuleId, check_rewrite_step};
use bank_domain::{
    Account, AccountEvent, AccountState, BringForward, Cents, CloseAccount, CurrentActor,
    DAILY_LIMIT, DepositMoney, ForgetOwner, FreezeAccount, Open, OpenAccount, Refund, Refunded,
    RestateBalances, Score, Scored, Today, WithdrawMoney, bank,
};
use proptest::prelude::*;
use todo_service::{
    AddTodo, CompleteTodo, RemoveTodo, Storage, TodoApp, TodoCounts, Todos, todo_model,
};

fn bank_action_strategy() -> impl Strategy<Value = Action> {
    let ids = prop_oneof![Just("a-1".to_string()), Just("a-2".to_string())];
    prop_oneof![
        ids.clone().prop_map(|account_id| {
            act(OpenAccount {
                account_id,
                owner: "sam".into(),
                tax_id: Redacted::new("tax-sam".into()),
            })
        }),
        (ids.clone(), 0u32..=150_000).prop_map(|(account_id, amount)| {
            act(DepositMoney { account_id, amount: Cents::new(amount) })
        }),
        (ids.clone(), 0u32..=150_000).prop_map(|(account_id, amount)| {
            act(WithdrawMoney { account_id, amount: Cents::new(amount) })
        }),
        ids.clone()
            .prop_map(|account_id| { act(FreezeAccount { account_id, reason: "review".into() }) }),
        ids.prop_map(|account_id| act(CloseAccount { account_id })),
    ]
}

fn todo_action_strategy() -> impl Strategy<Value = Action> {
    let ids = prop_oneof![Just("t-1".to_string()), Just("t-2".to_string())];
    let titles = prop_oneof![
        Just(String::new()),
        Just("buy milk".to_string()),
        Just("ship crate".to_string()),
    ];
    prop_oneof![
        (ids.clone(), titles).prop_map(|(id, title)| act(AddTodo { id, title })),
        ids.clone().prop_map(|id| act(CompleteTodo { id })),
        ids.prop_map(|id| act(RemoveTodo { id })),
    ]
}

#[test]
fn proptest_verifies_generated_bank_traces() {
    let model = bank().expect("bank model builds");
    let driver = InMemory::new(model).stub::<Score>().stub::<Refund>();
    let verify = Verify::new(&driver)
        .provide(CurrentActor::Customer("sam".into()))
        .answers::<Score>([Ok(Scored { risk: 0.1 }), Ok(Scored { risk: 0.95 })])
        .answers::<Refund>([Ok(Refunded { refund_id: "re-1".into() })]);

    verify.proptest().check(prop::collection::vec(bank_action_strategy(), 0..=8));
}

#[test]
fn proptest_inductively_checks_account_withdraw_step() {
    let valid_open = (0i64..=1_000_000, 0i64..=DAILY_LIMIT, any::<bool>(), any::<Timestamp>())
        .prop_map(|(balance, withdrawn, frozen, day)| {
            AccountState::Open(Open {
                customer_id: "sam".into(),
                owner: "sam".into(),
                balance,
                frozen: frozen.then(|| "kyc".into()),
                today: Today { day: day.start_of_day(), withdrawn },
            })
        });
    let state = prop_oneof![Just(AccountState::Unopened), valid_open, Just(AccountState::Closed)];
    let cmd = (0u32..=500_000)
        .prop_map(|amount| WithdrawMoney { account_id: "a-1".into(), amount: Cents::new(amount) });
    let actor = prop_oneof![
        Just(CurrentActor::Customer("sam".into())),
        Just(CurrentActor::Customer("other".into())),
        Just(CurrentActor::Agent("a-1".into())),
    ];

    check_aggregate_with_context::<Account, WithdrawMoney, _>((state, cmd, actor));
}

#[test]
fn proptest_verifies_todo_app_conformance_to_model() {
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    let reference = InMemory::new(todo_model().expect("todo model builds"));
    let verify =
        Verify::driver(&app).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());

    verify.proptest().check(prop::collection::vec(todo_action_strategy(), 0..=8));
}

#[test]
fn proptest_runs_traces_with_custom_async_executor() {
    let app = AppDriver::<TodoApp>::new(Storage::Table);
    let reference = InMemory::new(todo_model().expect("todo model builds"));
    let verify =
        Verify::driver(&app).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());

    let executed = std::sync::atomic::AtomicUsize::new(0);
    verify.proptest().check_with(
        prop::collection::vec(todo_action_strategy(), 0..=4),
        |mut fut| {
            executed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            match fut.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(out) => out,
                std::task::Poll::Pending => panic!("in-memory future yielded Pending"),
            }
        },
    );
    assert!(
        executed.load(std::sync::atomic::Ordering::Relaxed) > 0,
        "custom async executor should have driven generated traces"
    );
}

#[test]
fn proptest_finds_and_shrinks_buggy_counted_todo_store() {
    let buggy = AppDriver::<TodoApp>::new(Storage::CountedTable);
    let reference = InMemory::new(todo_model().expect("todo model builds"));
    let verify =
        Verify::driver(&buggy).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());

    let failure = verify
        .proptest()
        .cases(256)
        .run(prop::collection::vec(todo_action_strategy(), 1..=8))
        .expect_err("CountedTable diverges from the reference model");
    match failure {
        ProptestFailure::NotVerified(not) => {
            assert!(not.report().breaches().next().is_some(), "expected a breach in report");
        }
        ProptestFailure::Aborted(reason) => panic!("unexpected proptest abort: {reason}"),
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
enum Role {
    User,
    Admin,
}

impl RequestContext for Role {}

impl Arbitrary for Role {
    type Parameters = ();
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with((): ()) -> Self::Strategy {
        prop_oneof![Just(Role::User), Just(Role::Admin)].boxed()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct MeterState {
    count: u32,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum MeterEvent {
    Added(u32),
    Cleared,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct AddMeter {
    id: String,
    delta: u32,
}

impl Arbitrary for AddMeter {
    type Parameters = ();
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with((): ()) -> Self::Strategy {
        (0u32..=1_000).prop_map(|delta| AddMeter { id: "m-1".into(), delta }).boxed()
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = Role)]
struct ClearMeter {
    id: String,
}

impl Arbitrary for ClearMeter {
    type Parameters = ();
    type Strategy = BoxedStrategy<Self>;

    fn arbitrary_with((): ()) -> Self::Strategy {
        Just(ClearMeter { id: "m-1".into() }).boxed()
    }
}

#[derive(Debug, Block)]
struct SafeMeter;

impl Aggregate for SafeMeter {
    type State = MeterState;
    type Event = MeterEvent;
    type Commands = (AddMeter, ClearMeter);

    fn evolve(state: MeterState, event: &MeterEvent, _: &Envelope<'_>) -> MeterState {
        match event {
            MeterEvent::Added(delta) => MeterState { count: state.count.saturating_add(*delta) },
            MeterEvent::Cleared => MeterState { count: 0 },
        }
    }

    fn invariants() -> Vec<Invariant<MeterState>> {
        vec![Invariant::new("Bounded", rule!(|s| s.count <= 10_000))]
    }
}

impl Handles<AddMeter> for SafeMeter {
    fn target(cmd: &AddMeter) -> String {
        cmd.id.clone()
    }

    fn decide(
        state: &MeterState,
        cmd: &AddMeter,
        _: &Cx<'_>,
    ) -> Result<Vec<MeterEvent>, std::convert::Infallible> {
        if state.count.saturating_add(cmd.delta) <= 10_000 {
            Ok(vec![MeterEvent::Added(cmd.delta)])
        } else {
            Ok(Vec::new())
        }
    }
}

impl Handles<ClearMeter> for SafeMeter {
    fn target(cmd: &ClearMeter) -> String {
        cmd.id.clone()
    }

    fn decide(
        _: &MeterState,
        _: &ClearMeter,
        cx: &Cx<'_, Role>,
    ) -> Result<Vec<MeterEvent>, std::convert::Infallible> {
        match cx.context() {
            Role::Admin => Ok(vec![MeterEvent::Cleared]),
            Role::User => Ok(Vec::new()),
        }
    }
}

#[derive(Debug, Block)]
struct PanickingMeter;

impl Aggregate for PanickingMeter {
    type State = MeterState;
    type Event = MeterEvent;
    type Commands = (AddMeter, ClearMeter);

    fn evolve(state: MeterState, event: &MeterEvent, _: &Envelope<'_>) -> MeterState {
        match event {
            MeterEvent::Added(delta) => {
                assert!(*delta < 500, "delta too large");
                MeterState { count: state.count.saturating_add(*delta) }
            }
            MeterEvent::Cleared => MeterState { count: 0 },
        }
    }
}

impl Handles<AddMeter> for PanickingMeter {
    fn target(cmd: &AddMeter) -> String {
        cmd.id.clone()
    }

    fn decide(
        _: &MeterState,
        cmd: &AddMeter,
        _: &Cx<'_>,
    ) -> Result<Vec<MeterEvent>, std::convert::Infallible> {
        Ok(vec![MeterEvent::Added(cmd.delta)])
    }
}

impl Handles<ClearMeter> for PanickingMeter {
    fn target(cmd: &ClearMeter) -> String {
        cmd.id.clone()
    }

    fn decide(
        _: &MeterState,
        _: &ClearMeter,
        _: &Cx<'_, Role>,
    ) -> Result<Vec<MeterEvent>, std::convert::Infallible> {
        Ok(vec![MeterEvent::Cleared])
    }
}

#[test]
fn proptest_check_all_commands_covers_every_declared_command_and_catches_panics() {
    let config = default_config();
    let states = (0u32..=10_000).prop_map(|count| MeterState { count });
    check_all_commands::<SafeMeter, _>(states.clone());

    let failure = run_all_commands::<PanickingMeter, _>(states, &config)
        .expect_err("PanickingMeter panics on delta >= 500");
    match failure {
        InductiveFailure::Violation(v) => {
            assert!(v.is_panic(), "expected panic violation, got {v}");
            let story = v.story().expect("story counterexample attached");
            assert!(story.contains("AddMeter"), "expected AddMeter in story: {story}");
            assert!(story.contains("delta too large"), "expected panic message in story: {story}");
        }
        InductiveFailure::Aborted(reason) => panic!("unexpected proptest abort: {reason}"),
    }
}

#[derive(Clone, Debug, Default)]
struct TodoTraceModel {
    next_id: usize,
    existing: Vec<String>,
}

#[derive(Clone, Debug)]
enum StatefulTodoStep {
    Add { title: String },
    Complete { index: usize },
    Remove { index: usize },
}

impl TraceModel for TodoTraceModel {
    type Step = StatefulTodoStep;

    fn next_step(&self) -> Option<BoxedStrategy<Self::Step>> {
        let mut choices: Vec<BoxedStrategy<StatefulTodoStep>> = vec![
            prop_oneof![Just("buy milk".to_string()), Just("ship crate".to_string())]
                .prop_map(|title| StatefulTodoStep::Add { title })
                .boxed(),
        ];
        if !self.existing.is_empty() {
            choices.push(
                (0..self.existing.len())
                    .prop_map(|index| StatefulTodoStep::Complete { index })
                    .boxed(),
            );
            choices.push(
                (0..self.existing.len())
                    .prop_map(|index| StatefulTodoStep::Remove { index })
                    .boxed(),
            );
        }
        Some(proptest::strategy::Union::new(choices).boxed())
    }

    fn step(&mut self, step: Self::Step) -> Action {
        match step {
            StatefulTodoStep::Add { title } => {
                self.next_id += 1;
                let id = format!("t-{}", self.next_id);
                self.existing.push(id.clone());
                act(AddTodo { id, title })
            }
            StatefulTodoStep::Complete { index } => {
                let id = self.existing[index].clone();
                act(CompleteTodo { id })
            }
            StatefulTodoStep::Remove { index } => {
                let id = self.existing.remove(index);
                act(RemoveTodo { id })
            }
        }
    }
}

#[test]
fn proptest_stateful_traces_verifies_valid_and_catches_buggy_todo_store() {
    let reference = InMemory::new(todo_model().expect("todo model builds"));

    let good = AppDriver::<TodoApp>::new(Storage::Table);
    let verify_good =
        Verify::driver(&good).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());
    verify_good.proptest().check(stateful_traces(TodoTraceModel::default(), 6));

    let buggy = AppDriver::<TodoApp>::new(Storage::CountedTable);
    let verify_buggy =
        Verify::driver(&buggy).conforms_to(&reference).probe(Todos, ()).probe(TodoCounts, ());
    let failure = verify_buggy
        .proptest()
        .run(stateful_traces(TodoTraceModel::default(), 6))
        .expect_err("stateful generator hits Add -> Complete -> Complete in 64 cases");
    assert!(matches!(failure, ProptestFailure::NotVerified(_)));
}

#[test]
fn proptest_checks_bank_rewrites() {
    let now = Timestamp::from_millis(0);
    let history = vec![
        AccountEvent::AccountOpened {
            customer_id: "sam".into(),
            owner: "sam".into(),
            tax_id: Redacted::new("tax-sam".into()),
        },
        AccountEvent::MoneyDeposited { amount: Cents::new(500), balance_after: 500 },
    ];

    let after =
        check_rewrite_step(&ForgetOwner { customer_id: "sam".into() }, "a-1", &history, now)
            .expect("ForgetOwner keeps Account invariants");
    assert!(matches!(after, AccountState::Open(open) if open.owner.is_empty()));

    let err = check_rewrite_step(&RestateBalances { balance_after: -10 }, "a-1", &history, now)
        .expect_err("negative restated balance breaks NeverOverdrawn");
    assert_eq!(err.rule(), &RuleId::new("Account", "NeverOverdrawn"));

    let rewrite_strategy = (0u32..=100_000).prop_map(|amount| {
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
    check_rewrite::<ForgetOwner, _>(rewrite_strategy);
}

#[test]
fn proptest_checks_bank_compaction_losslessness() {
    let open = (0i64..=1_000_000, 0i64..=DAILY_LIMIT, any::<bool>(), any::<Timestamp>()).prop_map(
        |(balance, withdrawn, frozen, day)| {
            AccountState::Open(Open {
                customer_id: "sam".into(),
                owner: "sam".into(),
                balance,
                frozen: frozen.then(|| "kyc".into()),
                today: Today { day: day.start_of_day(), withdrawn },
            })
        },
    );
    let state = prop_oneof![Just(AccountState::Unopened), open, Just(AccountState::Closed)];

    check_compaction::<BringForward, _>(state);
}

#[derive(Debug, Block)]
struct InvalidDefaultMeter;

impl Aggregate for InvalidDefaultMeter {
    type State = MeterState;
    type Event = MeterEvent;
    type Commands = AddMeter;

    fn evolve(state: MeterState, event: &MeterEvent, _: &Envelope<'_>) -> MeterState {
        match event {
            MeterEvent::Added(delta) => MeterState { count: state.count.saturating_add(*delta) },
            MeterEvent::Cleared => MeterState { count: 1 },
        }
    }

    fn invariants() -> Vec<Invariant<MeterState>> {
        // Broken by `MeterState::default()` (`count == 0`).
        vec![Invariant::new("Positive", rule!(|s| s.count >= 1))]
    }
}

impl Handles<AddMeter> for InvalidDefaultMeter {
    fn target(cmd: &AddMeter) -> String {
        cmd.id.clone()
    }

    fn decide(
        _: &MeterState,
        cmd: &AddMeter,
        _: &Cx<'_>,
    ) -> Result<Vec<MeterEvent>, std::convert::Infallible> {
        Ok(vec![MeterEvent::Added(cmd.delta)])
    }
}

#[test]
fn proptest_all_commands_catches_invalid_default_state() {
    let valid_only = (1u32..=100).prop_map(|count| MeterState { count });
    let failure = run_all_commands::<InvalidDefaultMeter, _>(valid_only, &default_config())
        .expect_err("MeterState::default() breaks Positive invariant");
    assert!(matches!(
        failure,
        InductiveFailure::Violation(v) if v.rule() == &RuleId::new("InvalidDefaultMeter", "Positive")
    ));
}
