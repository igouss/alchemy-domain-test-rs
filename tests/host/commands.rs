//! Sending through a host under an id: upstream's `InMemory` receipts (a
//! resend answers its first receipt, a different command under a used id
//! is refused, a rejection is not kept, a delete forgets them), and the
//! receipt of a command sent again after a rewrite (Rewrite.test.ts).

use alchemy_domain_test::host::{Caller, Host, SendError, SendOptions};
use alchemy_domain_test::prelude::*;
use bank_domain::{Balance, CurrentActor, WithdrawMoney, bank};

use super::customers::{Account, DeleteAccount, ForgetOwner};
use super::{Bank, deposit, note, open, opened};

#[test]
fn a_command_sent_again_under_its_id_answers_its_first_receipt() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send(open("a-1", "c-1", "Sam")).unwrap();
    let first = host
        .send_with(deposit("a-1", 100), SendOptions::id("d-1"))
        .unwrap();
    let again = host
        .send_with(deposit("a-1", 100), SendOptions::id("d-1"))
        .unwrap();
    assert_eq!(again.reply, 100);
    assert_eq!(again.commits, first.commits);
    assert_eq!(again.events, first.events);
    // Applied once.
    assert_eq!(host.version(&Account::at("a-1")), 2);
    assert_eq!(host.state(&Account::at("a-1")).balance, 100);
}

#[test]
fn another_command_under_a_used_id_is_refused_and_not_applied() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send_with(deposit("a-1", 100), SendOptions::id("d-1"))
        .unwrap();
    let error = host
        .send_with(deposit("a-1", 5), SendOptions::id("d-1"))
        .unwrap_err();
    let SendError::CommandIdReused(reused) = &error else {
        panic!("expected CommandIdReused, got {error:?}");
    };
    assert_eq!(reused.command_id, "d-1");
    assert_eq!(
        error.to_string(),
        "CommandIdReused: the command id d-1 was sent before with another command"
    );
    assert_eq!(host.state(&Account::at("a-1")).balance, 100);
}

#[test]
fn an_id_the_host_derived_is_refused_to_another_command() {
    let bank = Bank::new(None);
    let host = &bank.host;
    host.send(deposit("a-1", 100)).unwrap();
    let error = host
        .send_with(deposit("a-1", 5), SendOptions::id("host:1"))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "CommandIdReused: the command id host:1 was sent before with another command"
    );
    assert_eq!(host.state(&Account::at("a-1")).balance, 100);
}

#[test]
fn a_command_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let open = open("a-9", "c-9", "Alex");
    let first = host
        .send_with(open.clone(), SendOptions::id("open-a-9"))
        .unwrap();
    assert_eq!(first.events_of::<Account>(), vec![opened("c-9", "Alex")]);
    let forget = ForgetOwner {
        customer_id: "c-9".into(),
    };
    host.rewrite(&Account::at("a-9"), forget).unwrap();
    let again = host.send_with(open, SendOptions::id("open-a-9")).unwrap();
    assert_eq!(again.commits, first.commits);
    assert_eq!(again.events_of::<Account>(), vec![opened("c-9", "")]);
}

#[test]
fn a_command_whose_events_a_rewrite_removed_answers_with_none() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let noted = host
        .send_with(note("a-1", "a third"), SendOptions::id("note-3"))
        .unwrap();
    assert_eq!(noted.events.len(), 1);
    let forget = ForgetOwner {
        customer_id: "c-1".into(),
    };
    host.rewrite(&Account::at("a-1"), forget).unwrap();
    let again = host
        .send_with(note("a-1", "a third"), SendOptions::id("note-3"))
        .unwrap();
    assert_eq!(again.commits, noted.commits);
    assert_eq!(again.events.len(), 0);
}

#[test]
fn a_deleted_instance_forgets_the_commands_it_accepted() {
    let bank = Bank::new(None);
    let host = &bank.host;
    let sam = Account::at("a-1");
    host.send_with(deposit("a-1", 100), SendOptions::id("d-1"))
        .unwrap();
    host.rewrite(&sam, DeleteAccount).unwrap();
    // The id names nothing now: the deposit is decided again, from nothing,
    // at the version the account had.
    let again = host
        .send_with(deposit("a-1", 100), SendOptions::id("d-1"))
        .unwrap();
    assert_eq!(again.commits[0].version, 2);
    assert_eq!(host.state(&sam).balance, 100);
}

/// The bank's accounts: Sam's, with 100 in it.
fn sams_account(host: &alchemy_domain_test::host::Host) {
    host.send(bank_domain::OpenAccount {
        account_id: "a-1".into(),
        owner: "sam".into(),
        tax_id: Redacted::new("tax-sam".into()),
    })
    .unwrap();
    host.send(bank_domain::DepositMoney {
        account_id: "a-1".into(),
        amount: 100.into(),
    })
    .unwrap();
}

fn withdraw(amount: i64) -> WithdrawMoney {
    WithdrawMoney {
        account_id: "a-1".into(),
        amount: amount.into(),
    }
}

#[test]
fn a_caller_provides_its_services_over_the_hosts() {
    let host = Host::builder(bank())
        .provide(CurrentActor::Customer("kim".into()))
        .build()
        .unwrap();
    sams_account(&host);
    // Kim, as every call is by default, may not withdraw from Sam's account.
    assert_eq!(
        host.send(withdraw(10)).unwrap_err().to_string(),
        "rejected with NotOwner"
    );
    let sam = Caller::new().provide(CurrentActor::Customer("sam".into()));
    let receipt = host
        .send_with(withdraw(10), SendOptions::default().by(sam))
        .unwrap();
    assert_eq!(receipt.reply, Balance { balance: 90.into() });
}

#[test]
fn a_rejected_command_is_not_kept_under_its_id() {
    let host = Host::builder(bank()).build().unwrap();
    sams_account(&host);
    let refused = host.send_with(withdraw(500), SendOptions::id("w-1"));
    assert_eq!(
        refused.unwrap_err().to_string(),
        "rejected with InsufficientFunds { balance: 100, requested: 500 }"
    );
    // Decided again: it is accepted now that it fits.
    let accepted = host
        .send_with(withdraw(50), SendOptions::id("w-1"))
        .unwrap();
    assert_eq!(accepted.reply, Balance { balance: 50.into() });
}
