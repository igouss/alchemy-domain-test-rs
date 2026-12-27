//! Commands sent through a host under an id (upstream's `InMemory` receipts and Rewrite.test.ts):
//! a resend answers its first receipt, a reused id is refused, a rejection is not kept.

use alchemy_domain_test::host::{Caller, Host, HostError, SendOptions};
use alchemy_domain_test::{Aggregate, story};
use bank_domain::{Balance, Cents, CurrentActor, WithdrawMoney, bank};

use super::customers::{Account, DeleteAccount, ForgetOwner};
use super::{AccountEvent, Bank, Deposit, Note, Open};

#[test]
#[story]
fn a_command_sent_again_under_its_id_answers_its_first_receipt() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send(Open { id: "a-1", customer_id: "c-1", owner: "Sam" }).unwrap();
    let first = host.send_with(Deposit { id: "a-1", amount: 100 }, SendOptions::id("d-1")).unwrap();
    let again = host.send_with(Deposit { id: "a-1", amount: 100 }, SendOptions::id("d-1")).unwrap();
    assert_eq!(again.reply, 100);
    assert_eq!(again.commits, first.commits);
    assert_eq!(again.events_of(Account), first.events_of(Account));
    // Applied once.
    assert_eq!(host.version(Account::at("a-1")).unwrap(), 2);
    assert_eq!(host.state(Account::at("a-1")).unwrap().balance, 100);
}

#[test]
#[story]
fn another_command_under_a_used_id_is_refused_and_not_applied() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send_with(Deposit { id: "a-1", amount: 100 }, SendOptions::id("d-1")).unwrap();
    let error =
        host.send_with(Deposit { id: "a-1", amount: 5 }, SendOptions::id("d-1")).unwrap_err();
    let HostError::CommandIdReused(reused) = &error else {
        panic!("expected CommandIdReused, got {error:?}");
    };
    assert_eq!(reused.command_id, "d-1");
    assert_eq!(
        error.to_string(),
        "CommandIdReused: the command id d-1 was sent before with another command"
    );
    assert_eq!(host.state(Account::at("a-1")).unwrap().balance, 100);
}

#[test]
#[story]
fn an_id_the_host_derived_is_refused_to_another_command() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send(Deposit { id: "a-1", amount: 100 }).unwrap();
    let error =
        host.send_with(Deposit { id: "a-1", amount: 5 }, SendOptions::id("host:1")).unwrap_err();
    assert_eq!(
        error.to_string(),
        "CommandIdReused: the command id host:1 was sent before with another command"
    );
    assert_eq!(host.state(Account::at("a-1")).unwrap().balance, 100);
}

/// Upstream: Rewrite.test.ts.
#[test]
#[story]
fn a_command_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let open = Open { id: "a-9", customer_id: "c-9", owner: "Alex" };
    let first = host.send_with(open.clone(), SendOptions::id("open-a-9")).unwrap();
    assert_eq!(
        first.events_of(Account),
        vec![AccountEvent::Opened { customer_id: "c-9", owner: "Alex" }]
    );
    let forget = ForgetOwner { customer_id: "c-9" };
    host.rewrite(Account::at("a-9"), forget).unwrap();
    let again = host.send_with(open, SendOptions::id("open-a-9")).unwrap();
    assert_eq!(again.commits, first.commits);
    assert_eq!(
        again.events_of(Account),
        vec![AccountEvent::Opened { customer_id: "c-9", owner: "" }]
    );
}

#[test]
#[story]
fn a_command_whose_events_a_rewrite_removed_answers_with_none() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let noted =
        host.send_with(Note { id: "a-1", text: "a third" }, SendOptions::id("note-3")).unwrap();
    assert_eq!(noted.events_of(Account).len(), 1);
    let forget = ForgetOwner { customer_id: "c-1" };
    host.rewrite(Account::at("a-1"), forget).unwrap();
    let again =
        host.send_with(Note { id: "a-1", text: "a third" }, SendOptions::id("note-3")).unwrap();
    assert_eq!(again.commits, noted.commits);
    assert_eq!(again.events_of(Account), []);
}

#[test]
#[story]
fn a_deleted_instance_forgets_the_commands_it_accepted() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let sam = Account::at("a-1");
    host.send_with(Deposit { id: "a-1", amount: 100 }, SendOptions::id("d-1")).unwrap();
    host.rewrite(&sam, DeleteAccount).unwrap();
    // The id names nothing now: the deposit is decided again, from nothing,
    // at the version the account had.
    let again = host.send_with(Deposit { id: "a-1", amount: 100 }, SendOptions::id("d-1")).unwrap();
    assert_eq!(again.commits[0].version, 2);
    assert_eq!(host.state(&sam).unwrap().balance, 100);
}

/// The bank's accounts: Sam's, with 100 in it, opened and filled by Sam.
#[story]
fn sams_account(host: &alchemy_domain_test::host::Host) {
    let by_sam = || SendOptions::default().by(Caller::new().provide(CurrentActor::Customer("sam")));
    let open = bank_domain::OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" };
    host.send_with(open, by_sam()).unwrap();
    host.send_with(bank_domain::DepositMoney { account_id: "a-1", amount: 100 }, by_sam()).unwrap();
}

#[story]
fn withdraw(amount: u32) -> WithdrawMoney {
    WithdrawMoney { account_id: "a-1", amount: Cents::new(amount) }
}

#[test]
#[story]
fn a_caller_provides_its_services_over_the_hosts() {
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("kim")).build().unwrap();
    sams_account(&host);
    // Kim, as every call is by default, may not withdraw from Sam's account.
    assert_eq!(host.send(withdraw(10)).unwrap_err().to_string(), "rejected with NotOwner");
    let sam = Caller::new().provide(CurrentActor::Customer("sam"));
    let receipt = host.send_with(withdraw(10), SendOptions::default().by(sam)).unwrap();
    assert_eq!(receipt.reply, Balance { balance: 90 });
}

/// Sent through a host without the request context it declares, a command dies, naming it.
#[test]
#[story]
fn a_command_sent_without_its_context_dies() {
    let host = Host::builder(bank().unwrap()).build().unwrap();
    sams_account(&host);
    assert_eq!(
        host.send(withdraw(10)).unwrap_err().to_string(),
        "WithdrawMoney needs the request context CurrentActor, and was sent without it"
    );
}

#[test]
#[story]
fn a_rejected_command_is_not_kept_under_its_id() {
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("sam")).build().unwrap();
    sams_account(&host);
    let refused = host.send_with(withdraw(500), SendOptions::id("w-1"));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "rejected with InsufficientFunds { balance: 100, requested: Cents(500) }"
    );
    // Decided again: it is accepted now that it fits.
    let accepted = host.send_with(withdraw(50), SendOptions::id("w-1")).unwrap();
    assert_eq!(accepted.reply, Balance { balance: 50 });
}

#[test]
#[story]
fn a_command_sent_without_its_context_answers_a_defect() {
    let host = Host::builder(bank().unwrap()).build().unwrap();
    sams_account(&host);
    let sent = host.send(withdraw(10));
    let Err(HostError::Defect(defect)) = sent else {
        panic!("expected a defect, got {sent:?}");
    };
    assert_eq!(
        defect.message(),
        "WithdrawMoney needs the request context CurrentActor, and was sent without it"
    );
}

#[test]
#[story]
fn host_receipt_reads_back_accepted_commands_without_sending_again() {
    use alchemy_domain_test::telemetry::{
        AttributeValue, DomainAttribute, Recorder, SpanExit, SpanKind, SpanName, SpanStatus,
    };

    let recorder = Recorder::new();
    let host = Host::builder(bank().unwrap())
        .provide(CurrentActor::Customer("sam"))
        .telemetry(recorder.clone())
        .build()
        .unwrap();
    sams_account(&host);
    let deposit = bank_domain::DepositMoney { account_id: "a-1", amount: 50 };
    assert_eq!(host.receipt(deposit.clone(), "d-1").unwrap(), None);
    let sent = host.send_with(deposit.clone(), SendOptions::id("d-1")).unwrap();
    host.send(bank_domain::DepositMoney { account_id: "a-1", amount: 25 }).unwrap();
    let found = host.receipt(deposit.clone(), "d-1").unwrap().expect("receipt kept");
    assert_eq!(found.reply, sent.reply);
    assert_eq!(found.commits, sent.commits);
    assert_eq!(found.events_of(bank_domain::Account), sent.events_of(bank_domain::Account));
    assert_eq!(host.version(bank_domain::Account::at("a-1")).unwrap(), 4);

    let reused = host
        .receipt(bank_domain::DepositMoney { account_id: "a-1", amount: 99 }, "d-1")
        .unwrap_err();
    assert_eq!(
        reused.to_string(),
        "CommandIdReused: the command id d-1 was sent before with another command"
    );

    let rejected_cmd = withdraw(500);
    assert!(host.send_with(rejected_cmd.clone(), SendOptions::id("big")).is_err());
    assert_eq!(host.receipt(rejected_cmd, "big").unwrap(), None);

    let other = bank_domain::DepositMoney { account_id: "a-2", amount: 50 };
    assert_eq!(host.receipt(other, "d-1").unwrap(), None);

    let register = bank_domain::RegisterCustomer {
        customer_id: "c-9",
        name: "sam",
        username: "sam",
        tax_id: "tax-sam",
    };
    let decision_err = host.receipt(register, "reg-1").unwrap_err();
    assert_eq!(decision_err.to_string(), "RegisterCustomer keeps no receipts");

    let span_name = SpanName::receipt::<bank_domain::Account, bank_domain::DepositMoney>();
    let spans = recorder.named(span_name);
    assert_eq!(spans.len(), 4);
    assert_eq!(spans[0].kind, SpanKind::Client);
    assert_eq!(
        spans[0].attribute(DomainAttribute::Aggregate),
        Some(&AttributeValue::String("Account".into()))
    );
    assert_eq!(
        spans[0].attribute(DomainAttribute::CommandId),
        Some(&AttributeValue::String("d-1".into()))
    );
    let SpanStatus::Ended { exit: first_exit, .. } = &spans[0].status else {
        panic!("expected ended span, got {:?}", spans[0].status);
    };
    assert_eq!(first_exit, &SpanExit::Success);
    let SpanStatus::Ended { exit: reused_exit, .. } = &spans[2].status else {
        panic!("expected ended span, got {:?}", spans[2].status);
    };
    assert_eq!(reused_exit, &SpanExit::Failure("CommandIdReused".to_string()));
}

#[test]
#[story]
fn host_receipt_reflects_rewrites_and_detects_changed_sealed_plaintext() {
    use alchemy_domain_test::Effects;
    use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
    use alchemy_domain_test::vault::Sealed;
    use alchemy_domain_test::{Cx, Message, Model, Policy, Reacts, Trigger};
    use std::convert::Infallible;

    #[derive(Clone, Debug, PartialEq, Message, alchemy_domain_test::Command)]
    #[command(reply = i64)]
    struct KeepSecret {
        id: String,
        secret: Sealed<String>,
    }

    #[derive(Clone, Debug, PartialEq, Message)]
    struct Kept {
        secret: Sealed<String>,
    }

    #[derive(Debug, alchemy_domain_test::Block)]
    struct Locker;

    impl Aggregate for Locker {
        type State = i64;
        type Event = Kept;
        type Commands = KeepSecret;
        fn evolve(n: i64, _: &Kept, _: &alchemy_domain_test::Envelope<'_>) -> i64 {
            n + 1
        }
    }

    impl alchemy_domain_test::Handles<KeepSecret> for Locker {
        fn target(cmd: &KeepSecret) -> String {
            cmd.id.clone()
        }
        fn decide(_: &i64, cmd: &KeepSecret, _: &Cx<'_>) -> Result<Vec<Kept>, Infallible> {
            Ok(vec![Kept { secret: cmd.secret.clone() }])
        }
    }

    impl alchemy_domain_test::Replies<KeepSecret> for Locker {
        fn reply(n: &i64, _: &KeepSecret) -> i64 {
            *n
        }
    }

    #[derive(Debug, Policy)]
    #[policy(sources(Locker))]
    struct Noop;
    impl Reacts<Locker> for Noop {
        async fn react(&self, _: Effects, _: Trigger<Locker>) {}
    }

    #[derive(Debug, Saga)]
    #[saga(input = String, output = (bool, bool, bool))]
    struct CheckReceipt;

    impl Executes<CheckReceipt> for CheckReceipt {
        async fn run(
            &self,
            cx: Effects,
            id: String,
            secret: String,
        ) -> Result<(bool, bool, bool), Infallible> {
            let cmd = KeepSecret { id: id.clone(), secret: Sealed::plain(id.as_str(), secret) };
            let missing = cx.receipt(cmd.clone(), "k-1").await.unwrap().is_none();
            let _ = cx.send_as("k-1", cmd.clone()).await.unwrap();
            let found = cx.receipt(cmd, "k-1").await.unwrap().is_some();
            let changed =
                KeepSecret { id: id.clone(), secret: Sealed::plain(id.as_str(), "different") };
            let reused = cx.receipt(changed, "k-1").await.is_err();
            Ok((missing, found, reused))
        }
    }

    let bank = Bank::new(None);
    let host = &bank.host;
    let open = Open { id: "a-9", customer_id: "c-9", owner: "Alex" };
    host.send_with(open.clone(), SendOptions::id("open-a-9")).unwrap();
    host.rewrite(Account::at("a-9"), ForgetOwner { customer_id: "c-9" }).unwrap();
    let rewritten = host.receipt(open, "open-a-9").unwrap().expect("receipt kept");
    assert_eq!(
        rewritten.events_of(Account),
        vec![AccountEvent::Opened { customer_id: "c-9", owner: "" }]
    );

    let model = Model::builder("Lockers")
        .aggregate(Locker)
        .policy(|_| Noop)
        .saga(CheckReceipt, |_| CheckReceipt)
        .build()
        .unwrap();
    let locker_host = Host::builder(model).build().unwrap();
    locker_host.start(CheckReceipt, "l-1", "alpha".to_string()).unwrap();
    alchemy_domain_test::host::block_on(locker_host.settle()).unwrap();
    assert_eq!(
        locker_host.status(CheckReceipt, "l-1").unwrap(),
        SagaStatus::Completed((true, true, true))
    );
}
