use alchemy_domain_test::story::{BlackBox, WhiteBox};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, story,
};
use bank_domain::{
    Account, AccountEvent, AccountSummary, Balance, Cents, CurrentActor, DepositMoney, OpenAccount,
    WithdrawMoney, bank,
};
use std::convert::Infallible;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
enum PrimaryEvent {
    Done { id: String },
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct DoWork {
    id: String,
    audit_id: String,
}

#[derive(Debug, Block)]
struct Primary;

impl Aggregate for Primary {
    type State = u32;
    type Event = PrimaryEvent;
    type Commands = DoWork;
    fn evolve(state: u32, _: &PrimaryEvent, _: &Envelope<'_>) -> u32 {
        state + 1
    }
}

impl Handles<DoWork> for Primary {
    fn target(cmd: &DoWork) -> String {
        cmd.id.clone()
    }
    fn decide(_: &u32, cmd: &DoWork, _: &Cx<'_>) -> Result<Vec<PrimaryEvent>, Infallible> {
        Ok(vec![PrimaryEvent::Done { id: cmd.audit_id.clone() }])
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
enum AuditEvent {
    Logged,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct LogAudit {
    audit_id: String,
}

#[derive(Debug, Block)]
struct AuditLog;

impl Aggregate for AuditLog {
    type State = u32;
    type Event = AuditEvent;
    type Commands = LogAudit;
    fn evolve(state: u32, _: &AuditEvent, _: &Envelope<'_>) -> u32 {
        state + 1
    }
}

impl Handles<LogAudit> for AuditLog {
    fn target(cmd: &LogAudit) -> String {
        cmd.audit_id.clone()
    }
    fn decide(_: &u32, _: &LogAudit, _: &Cx<'_>) -> Result<Vec<AuditEvent>, Infallible> {
        Ok(vec![AuditEvent::Logged])
    }
}

#[derive(Debug, Policy)]
#[policy(sources(Primary))]
struct RecordAudit;

impl Reacts<Primary> for RecordAudit {
    async fn react(&self, cx: Effects, trigger: Trigger<Primary>) {
        let PrimaryEvent::Done { id } = trigger.event;
        let _ = cx.send(LogAudit { audit_id: id.clone() }).await;
    }
}

fn audited_model() -> InMemory {
    InMemory::new(
        Model::builder("Audited")
            .aggregate(Primary)
            .aggregate(AuditLog)
            .policy(|_| RecordAudit)
            .build()
            .unwrap(),
    )
}

#[test]
#[story]
fn settled_and_each_work_in_loops_and_preserve_reach() {
    let model = InMemory::new(bank().unwrap());
    let mut story: Story<BlackBox, (), CurrentActor> = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .settled();

    for amount in [10, 20, 30] {
        story =
            story.when(DepositMoney { account_id: "a-1", amount: Cents::new(amount) }).settled();
    }
    story
        .when(DepositMoney { account_id: "a-1", amount: 5 })
        .replied(Balance { balance: 65 })
        .check_on(&model);

    let empty_white: Story<WhiteBox, (), CurrentActor> = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .each(std::iter::empty::<u32>(), |s, amount| {
            s.when(DepositMoney { account_id: "a-1", amount: Cents::new(amount) })
                .then(Account::at("a-1"), [] as [AccountEvent; 0])
        });
    empty_white.check_on(&model);

    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .each(["a-3", "a-4"], |s, id| {
            s.when(OpenAccount { account_id: id.to_string(), owner: "sam", tax_id: "tax-sam" })
                .then(
                    Account::at(id),
                    [AccountEvent::AccountOpened {
                        customer_id: "sam",
                        owner: "sam",
                        tax_id: "tax-sam",
                    }],
                )
        })
        .check_on(&model);

    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" })
        .each([15, 25], |s, amount| {
            s.when(DepositMoney { account_id: "a-2", amount: Cents::new(amount) })
        })
        .when(DepositMoney { account_id: "a-2", amount: 10 })
        .replied(Balance { balance: 50 })
        .check_on(&model);
}

#[test]
#[story]
fn quietly_when_runs_policies_and_still_checks_rejections_and_prior_events() {
    let model = InMemory::new(bank().unwrap());
    let a1 = Account::at("a-1");

    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .quietly()
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .quietly()
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .quietly()
        .clock("2026-01-02T00:00:00Z")
        .quietly()
        .advance(Duration::from_secs(60))
        .view_is(AccountSummary, "a-1", |s| s.balance == 100)
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 }])
        .check_on(&model);

    let unasserted_rejection = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .quietly()
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .quietly()
        .when(WithdrawMoney { account_id: "a-1", amount: 50 })
        .outcome_on(&model)
        .expect_err("rejection must still be asserted");
    assert_eq!(
        unasserted_rejection.reason(),
        "the command was rejected with InsufficientFunds, which no step asserts"
    );

    let prior_unasserted = Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .quietly()
        .when(DepositMoney { account_id: "a-1", amount: 100 })
        .outcome_on(&model)
        .expect_err("earlier non-quiet event must still be caught");
    assert_eq!(
        prior_unasserted.reason(),
        "committed events no step asserts (assert them with then): Account/a-1: AccountEvent::AccountOpened { customer_id: \"sam\", owner: \"sam\", tax_id: <redact… (from step 2)"
    );
}

#[test]
#[story]
fn quietly_aggregate_and_stream_scope_secondary_bookkeeping() {
    let model = audited_model();
    let p1 = Primary::at("p-1");
    let log1 = AuditLog::at("log-1");

    Story::new()
        .quietly()
        .aggregate(AuditLog)
        .when(DoWork { id: "p-1", audit_id: "log-1" })
        .then(&p1, [PrimaryEvent::Done { id: "log-1" }])
        .state(&log1, 1)
        .check_on(&model);

    Story::new()
        .quietly()
        .stream(&log1)
        .when(DoWork { id: "p-1", audit_id: "log-1" })
        .then(&p1, [PrimaryEvent::Done { id: "log-1" }])
        .check_on(&model);

    let primary_loose = Story::new()
        .quietly()
        .aggregate(AuditLog)
        .when(DoWork { id: "p-1", audit_id: "log-1" })
        .outcome_on(&model)
        .expect_err("primary unasserted event must still fail");
    assert_eq!(
        primary_loose.reason(),
        "committed events no step asserts (assert them with then): Primary/p-1: PrimaryEvent::Done { id: \"log-1\" } (from step 1)"
    );

    let other_stream_loose = Story::new()
        .quietly()
        .stream(&log1)
        .when(DoWork { id: "p-1", audit_id: "log-2" })
        .then(&p1, [PrimaryEvent::Done { id: "log-2" }])
        .outcome_on(&model)
        .expect_err("other AuditLog stream must remain strict");
    assert_eq!(
        other_stream_loose.reason(),
        "committed events no step asserts (assert them with then): AuditLog/log-2: AuditEvent::Logged (from step 1)"
    );
}
