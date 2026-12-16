//! Repeatable timing and memory benchmark for `Verify` (`reorder = false` and
//! `reorder = true`) and `Story::explore`.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{InMemory, Verify, act, story};
use bank_domain::{
    Account, AccountEvent, ChangeOwner, CurrentActor, DepositMoney, FreezeAccount, OpenAccount,
    Refund, RegisterCustomer, RequestTransfer, Score, SetAddress, Transfer, TransferEvent,
    WithdrawMoney, bank,
};
use std::convert::Infallible;
use std::io::{self, Write};
use std::time::{Duration, Instant};

fn bank_in_memory() -> Result<InMemory, String> {
    let model = bank().map_err(|err| err.to_string())?;
    Ok(InMemory::new(model).stub::<Score>().stub::<Refund>())
}

#[story]
fn bank_commands() -> Vec<alchemy_domain_test::verify::Action> {
    vec![
        act(RegisterCustomer {
            customer_id: "c-1",
            name: "sam",
            username: "sam",
            tax_id: "tax-sam",
        }),
        act(RegisterCustomer {
            customer_id: "c-2",
            name: "alex",
            username: "sam",
            tax_id: "tax-alex",
        }),
        act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
        act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
        act(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") }),
        act(DepositMoney { account_id: "a-1", amount: 700 }),
        act(DepositMoney { account_id: "a-1", amount: 20_000 }),
        act(DepositMoney { account_id: "c-1-main", amount: 700 }),
        act(WithdrawMoney { account_id: "a-1", amount: 400 }),
        act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 300 }),
        act(RequestTransfer { transfer_id: "t-2", from: "a-1", to: "a-2", amount: 10_000 }),
        act(ChangeOwner { account_id: "c-1-main", customer_id: "c-2" }),
        act(FreezeAccount { account_id: "c-1-main", reason: "kyc" }),
    ]
}

// --- A concurrent multi-policy model to stress `reorder = true` and `Story::explore` ---

#[derive(Clone, Debug, PartialEq, Message)]
enum CounterEvent {
    Started,
    Added,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Start {
    id: String,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Add {
    id: String,
    by: i64,
}

#[derive(Debug, Block)]
struct Counter;

impl Aggregate for Counter {
    type State = i64;
    type Event = CounterEvent;
    type Commands = (Start, Add);
    fn evolve(total: i64, event: &CounterEvent, _: &Envelope<'_>) -> i64 {
        match event {
            CounterEvent::Started => total,
            CounterEvent::Added => total + 1,
        }
    }
}

impl Handles<Start> for Counter {
    fn target(command: &Start) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, _: &Start, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(vec![CounterEvent::Started])
    }
}

impl Handles<Add> for Counter {
    fn target(command: &Add) -> String {
        command.id.clone()
    }
    fn decide(_: &i64, _command: &Add, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(vec![CounterEvent::Added])
    }
}

macro_rules! adder_policy {
    ($name:ident, $by:expr) => {
        #[derive(Debug, Policy)]
        #[policy(sources(Counter))]
        struct $name;

        impl Reacts<Counter> for $name {
            async fn react(&self, cx: Effects, trigger: Trigger<Counter>) {
                if matches!(trigger.event, CounterEvent::Started) {
                    let _ = cx.send(Add { id: trigger.source.id().into(), by: $by }).await;
                }
            }
        }
    };
}

adder_policy!(AddOne, 1);
adder_policy!(AddTwo, 2);
adder_policy!(AddThree, 3);
adder_policy!(AddFour, 4);

fn concurrent_in_memory() -> Result<InMemory, String> {
    let model = Model::builder("Concurrent")
        .aggregate(Counter)
        .policy(|_| AddOne)
        .policy(|_| AddTwo)
        .policy(|_| AddThree)
        .policy(|_| AddFour)
        .build()
        .map_err(|err| err.to_string())?;
    Ok(InMemory::new(model))
}

#[story]
fn run_verify_bank(reorder: bool) -> Result<(Duration, usize), String> {
    let story = bank_in_memory()?;
    let start = Instant::now();
    let report = Verify::new(&story)
        .provide(CurrentActor::Customer("c-1"))
        .provide(CurrentActor::Agent("support-7"))
        .commands(bank_commands())
        .depth(2)
        .walks(500, 12)
        .reorder(reorder)
        .run()
        .map_err(|err| err.to_string())?;
    Ok((start.elapsed(), report.sequences()))
}

fn run_verify_concurrent(reorder: bool) -> Result<(Duration, usize), String> {
    let story = concurrent_in_memory()?;
    let start = Instant::now();
    let report = Verify::new(&story)
        .commands([act(Start { id: "c-1".into() }), act(Add { id: "c-1".into(), by: 5 })])
        .depth(2)
        .walks(100, 6)
        .redeliver(false)
        .reorder(reorder)
        .run()
        .map_err(|err| err.to_string())?;
    Ok((start.elapsed(), report.sequences()))
}

#[story]
fn run_explore_bank(iterations: usize) -> Result<Duration, String> {
    let story = bank_in_memory()?;
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    let start = Instant::now();
    for _ in 0..iterations {
        Story::new()
            .given(
                &a1,
                [
                    AccountEvent::AccountOpened {
                        customer_id: "c-1",
                        owner: "sam",
                        tax_id: "tax-sam",
                    },
                    AccountEvent::MoneyDeposited { amount: 5_000, balance_after: 5_000 },
                ],
            )
            .given(
                &a2,
                [AccountEvent::AccountOpened {
                    customer_id: "c-2",
                    owner: "sam",
                    tax_id: "tax-sam",
                }],
            )
            .provide(CurrentActor::Customer("c-1"))
            .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 300 })
            .then(
                &t1,
                [
                    TransferEvent::Requested {
                        from: "a-1",
                        to: "a-2",
                        amount: 300,
                        requested_by: CurrentActor::Customer("c-1"),
                        needs_approval: false,
                    },
                    TransferEvent::Completed,
                ],
            )
            .then(
                &a1,
                [AccountEvent::TransferDebited {
                    transfer_id: "t-1",
                    amount: 300,
                    balance_after: 4_700,
                }],
            )
            .then(
                &a2,
                [AccountEvent::TransferCredited {
                    transfer_id: "t-1",
                    amount: 300,
                    balance_after: 300,
                }],
            )
            .check_on(&story);
    }
    Ok(start.elapsed())
}

fn run_explore_concurrent(iterations: usize) -> Result<Duration, String> {
    let story = concurrent_in_memory()?;
    let c1 = Counter::at("c-1");
    let start = Instant::now();
    for _ in 0..iterations {
        Story::new()
            .when(Start { id: "c-1".into() })
            .then(
                &c1,
                [
                    CounterEvent::Started,
                    CounterEvent::Added,
                    CounterEvent::Added,
                    CounterEvent::Added,
                    CounterEvent::Added,
                ],
            )
            .state(&c1, 4_i64)
            .check_on(&story);
    }
    Ok(start.elapsed())
}

fn vm_hwm_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

fn seqs_per_sec(seqs: usize, dur: Duration) -> u128 {
    let nanos = dur.as_nanos().max(1);
    (seqs as u128).saturating_mul(1_000_000_000) / nanos
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let filter = std::env::args().nth(1);
    let run_all = filter.as_deref().is_none() || filter.as_deref() == Some("--bench");
    let mut out = io::stdout().lock();

    if run_all || filter.as_deref() == Some("verify-bank-no-reorder") {
        let (dur, seqs) = run_verify_bank(false)?;
        let rate = seqs_per_sec(seqs, dur);
        writeln!(
            out,
            "verify bank (reorder=false):        {seqs:5} seqs in {dur:8.2?} ({rate:7} seq/s)"
        )?;
    }
    if run_all || filter.as_deref() == Some("verify-bank-reorder") {
        let (dur, seqs) = run_verify_bank(true)?;
        let rate = seqs_per_sec(seqs, dur);
        writeln!(
            out,
            "verify bank (reorder=true):         {seqs:5} seqs in {dur:8.2?} ({rate:7} seq/s)"
        )?;
    }
    if run_all || filter.as_deref() == Some("verify-concurrent-no-reorder") {
        let (dur, seqs) = run_verify_concurrent(false)?;
        let rate = seqs_per_sec(seqs, dur);
        writeln!(
            out,
            "verify concurrent (reorder=false):  {seqs:5} seqs in {dur:8.2?} ({rate:7} seq/s)"
        )?;
    }
    if run_all || filter.as_deref() == Some("verify-concurrent-reorder") {
        let (dur, seqs) = run_verify_concurrent(true)?;
        let rate = seqs_per_sec(seqs, dur);
        writeln!(
            out,
            "verify concurrent (reorder=true):   {seqs:5} seqs in {dur:8.2?} ({rate:7} seq/s)"
        )?;
    }
    if run_all || filter.as_deref() == Some("explore-bank") {
        let iters = 100;
        let dur = run_explore_bank(iters)?;
        writeln!(
            out,
            "story explore bank ({iters} runs):       {dur:8.2?} ({:.2?}/run)",
            dur / u32::try_from(iters)?
        )?;
    }
    if run_all || filter.as_deref() == Some("explore-concurrent") {
        let iters = 50;
        let dur = run_explore_concurrent(iters)?;
        writeln!(
            out,
            "story explore concurrent ({iters} runs): {dur:8.2?} ({:.2?}/run)",
            dur / u32::try_from(iters)?
        )?;
    }

    if let Some(hwm) = vm_hwm_kib() {
        writeln!(out, "peak RSS (VmHWM): {hwm} KiB")?;
    }
    Ok(())
}
