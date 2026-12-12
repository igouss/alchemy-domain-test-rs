//! Who reads a view or a stream (upstream's CustomerApi.test.ts and integ.test.ts): each client
//! read is judged by the view's validator, by the reader's `CurrentActor`.

use super::{in_memory, opened};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::prelude::*;
use bank_domain::*;

/// Account a-1, as its summary reads after `opened("c-1")` and one deposit.
fn summary(balance: i64) -> Summary {
    Summary {
        customer_id: Some(Str::new("c-1")),
        owner: Some(Str::new("sam")),
        balance: Int::new(balance),
        movements: 1,
        frozen: false,
        closed: false,
    }
}

fn owned_by(customer_id: &str) -> OwnedBy {
    OwnedBy { customer_id: Some(Str::new(customer_id)) }
}

/// Upstream: cloudflare-domain CustomerApi.test.ts "a view is a security boundary: owners and
/// agents read it, others are rejected", but the `where` filter on a read (not ported).
#[test]
#[story]
fn a_view_is_a_security_boundary_owners_and_agents_read_it_others_are_rejected() {
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 40, balance_after: 40 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .read(AccountSummary, "a-1", summary(40))
        .provide(CurrentActor::Customer("c-2"))
        .read_rejected(AccountSummary, "a-1")
        .rejected(NotOwner)
        .provide(CurrentActor::Agent("support-7"))
        .read(AccountSummary, "a-1", summary(40))
        .provide(CurrentActor::Customer("c-2"))
        .read_rejected(CustomerDashboard, "c-1")
        .rejected(Forbidden { reason: "that is not your dashboard" })
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain CustomerApi.test.ts "a customer follows their account's events
/// through its summary; others are rejected", reading the summary after the command, as no
/// client follows a view's events here.
#[test]
#[story]
fn a_customer_reads_their_accounts_summary_others_are_rejected() {
    Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .provide(CurrentActor::Customer("c-1"))
        .when(DepositMoney { account_id: "a-1", amount: 70 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 70, balance_after: 70 }])
        .read(AccountSummary, "a-1", summary(70))
        .provide(CurrentActor::Customer("c-2"))
        .read_rejected(AccountSummary, "a-1")
        .rejected(NotOwner)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain CustomerApi.test.ts "a transfer completes; the requester follows
/// its status, the recipient sees it arrive"
#[test]
#[story]
fn the_requester_reads_a_transfers_status_and_the_recipient_their_own_accounts_transfers() {
    let moved =
        |direction| TransferMoved { transfer_id: "t-1".into(), amount: Cents::new(40), direction };
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .given(&Account::at("a-2"), [opened("c-2")])
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(
            &Transfer::at("t-1"),
            [
                TransferEvent::Requested {
                    from: "a-1".into(),
                    to: "a-2".into(),
                    amount: Cents::new(40),
                    requested_by: CurrentActor::Customer("c-1"),
                    needs_approval: false,
                },
                TransferEvent::Completed,
            ],
        )
        .then(
            &Account::at("a-1"),
            [AccountEvent::TransferDebited { transfer_id: "t-1", amount: 40, balance_after: 60 }],
        )
        .then(
            &Account::at("a-2"),
            [AccountEvent::TransferCredited { transfer_id: "t-1", amount: 40, balance_after: 40 }],
        )
        .read(Statement, "a-1", owned_by("c-1"))
        .provide(CurrentActor::Customer("c-2"))
        .read_rejected(TransferStatus, "t-1")
        .rejected(NotOwner)
        .read_rejected(Statement, "a-1")
        .rejected(NotOwner)
        .read(AccountTransfers, "a-2", owned_by("c-2"))
        .emitted(AccountTransfers, "a-2", [moved(Direction::In)])
        .read_rejected(AccountTransfers, "a-1")
        .rejected(NotOwner)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain CustomerApi.test.ts "a watch ends with `NotOwner` when support
/// reassigns the account": each read is judged on the summary as it is then.
#[test]
#[story]
fn a_read_after_support_reassigns_the_account_refuses_its_old_owner() {
    Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .provide(CurrentActor::Customer("c-1"))
        .read(AccountSummary, "a-1", Summary { movements: 0, ..summary(0) })
        .provide(CurrentActor::Agent("support-7"))
        .when(ChangeOwner { account_id: "a-1", customer_id: "c-2" })
        .then(
            &Account::at("a-1"),
            [AccountEvent::OwnerChanged {
                previous: "c-1",
                customer_id: "c-2",
                by: CurrentActor::Agent("support-7"),
            }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .read_rejected(AccountSummary, "a-1")
        .rejected(NotOwner)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain integ.test.ts "the stream's validate: only the owner reads the card"
#[test]
#[story]
fn only_the_owner_or_an_agent_peeks_at_an_accounts_card() {
    let card =
        CardEvent::CardChanged { customer_id: "c-1", owner: "sam", balance: 50, frozen: false };
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .peek(AccountCard, "a-1", card.clone())
        .provide(CurrentActor::Agent("support-7"))
        .peek(AccountCard, "a-1", card)
        .provide(CurrentActor::Customer("c-2"))
        .peek_rejected(AccountCard, "a-1")
        .rejected(NotOwner)
        .check_on(&in_memory());
}

/// Upstream: Read.ts `Validate` judges "that key's state", `null` before any: a key no event
/// reached is read as nothing, once its validator lets the reader through. The summary of an
/// account no one opened is no one's, so anyone reads it; a card no one wrote is anyone's too.
#[test]
#[story]
fn a_key_no_event_reached_is_read_as_nothing() {
    Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .provide(CurrentActor::Customer("c-2"))
        .read_none(AccountSummary, "a-9")
        .peek_none(AccountCard, "a-9")
        .check_on(&in_memory());
}

/// A read that expects a state fails on a key that holds none, and one that expects nothing fails
/// on a key that holds a state: each says what it expected and what it read.
#[test]
#[story]
fn a_read_fails_when_it_finds_other_than_nothing_or_a_state_it_expects() {
    let reads = || {
        Story::new()
            .given(&Account::at("a-1"), [opened("c-1")])
            .provide(CurrentActor::Customer("c-1"))
    };
    let absent = reads()
        .read(AccountSummary, "a-9", summary(0))
        .outcome_on(&in_memory())
        .expect_err("no event reached a-9");
    assert_eq!(
        absent.reason(),
        "Read: AccountSummary(\"a-9\")\n  expected Summary { customer_id: Some(\"c-1\"), owner: Some(\"sam\"), balance: 0, movements: 1, frozen: false, closed: false }\n  actual   none"
    );
    let present =
        reads().read_none(AccountSummary, "a-1").outcome_on(&in_memory()).expect_err("a-1 is open");
    assert_eq!(
        present.reason(),
        "Read: AccountSummary(\"a-1\")\n  expected none\n  actual   Summary { customer_id: Some(\"c-1\"), owner: Some(\"sam\"), balance: 0, movements: 0, frozen: false, closed: false }"
    );
}

/// The bank's `AccountActivity`: support tooling, for agents alone.
#[test]
#[story]
fn only_an_agent_reads_an_accounts_activity() {
    Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .provide(CurrentActor::Agent("support-7"))
        .read(AccountActivity, "a-1", ())
        .provide(CurrentActor::Customer("c-1"))
        .read_rejected(AccountActivity, "a-1")
        .rejected(Forbidden { reason: "get of account activity is for agents" })
        .check_on(&in_memory());
}

/// A read judged by a request context the story never provided dies, naming it, as a query
/// asked without one does.
#[test]
#[story]
fn a_read_without_its_context_fails_naming_it() {
    let failed = Story::new()
        .given(&Account::at("a-1"), [opened("c-1")])
        .read(AccountSummary, "a-1", Summary { movements: 0, ..summary(0) })
        .outcome_on(&in_memory())
        .expect_err("no actor was provided");
    assert_eq!(failed.step(), 2);
    assert_eq!(
        failed.reason(),
        "Read: AccountSummary died: AccountSummary needs the request context CurrentActor, and was read without it"
    );
}

/// A read the validator refuses fails a story that expected it through, and a refusal no step
/// asserts fails the story at its end, as a query's does.
#[test]
#[story]
fn a_refused_read_fails_the_story_unless_a_step_asserts_it() {
    let alex_reads = || {
        Story::new()
            .given(&Account::at("a-1"), [opened("c-1")])
            .provide(CurrentActor::Customer("c-2"))
    };
    let expected_through = alex_reads()
        .read(AccountSummary, "a-1", Summary { movements: 0, ..summary(0) })
        .outcome_on(&in_memory())
        .expect_err("alex is refused");
    assert_eq!(expected_through.reason(), "Read: AccountSummary was rejected with NotOwner");
    let unasserted = alex_reads()
        .read_rejected(AccountSummary, "a-1")
        .outcome_on(&in_memory())
        .expect_err("no step asserts the refusal");
    assert_eq!(
        unasserted.reason(),
        "the read of AccountSummary was rejected with NotOwner, which no step asserts"
    );
}

/// A card is judged on the key's latest entry: after the owner changes, the old owner peeks
/// until a card naming the new one is appended.
#[test]
#[story]
fn a_streams_reader_is_judged_on_the_keys_latest_entry() {
    let card = |customer_id: &str, balance: i64| CardEvent::CardChanged {
        customer_id: customer_id.into(),
        owner: "sam",
        balance: balance.into(),
        frozen: false,
    };
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }],
        )
        .provide(CurrentActor::Agent("support-7"))
        .when(ChangeOwner { account_id: "a-1", customer_id: "c-2" })
        .then(
            &Account::at("a-1"),
            [AccountEvent::OwnerChanged {
                previous: "c-1",
                customer_id: "c-2",
                by: CurrentActor::Agent("support-7"),
            }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .peek(AccountCard, "a-1", card("c-1", 50))
        .provide(CurrentActor::Customer("c-2"))
        .when(DepositMoney { account_id: "a-1", amount: 10 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 10, balance_after: 60 }])
        .peek(AccountCard, "a-1", card("c-2", 60))
        .provide(CurrentActor::Customer("c-1"))
        .peek_rejected(AccountCard, "a-1")
        .rejected(NotOwner)
        .check_on(&in_memory());
}

/// A pattern for a summary with this balance, whatever else.
#[derive(Debug)]
struct WithBalance(i64);

impl Matches<Summary> for WithBalance {
    fn matches(&self, actual: &Summary) -> bool {
        actual.balance == Int::new(self.0)
    }
}

/// A pattern for a card frozen or not.
#[derive(Debug)]
struct FrozenIs(bool);

impl Matches<CardEvent> for FrozenIs {
    fn matches(&self, actual: &CardEvent) -> bool {
        matches!(actual, CardEvent::CardChanged { frozen, .. } if *frozen == self.0)
    }
}

#[test]
#[story]
fn a_read_and_a_peek_take_a_pattern() {
    let sam = || {
        Story::new()
            .given(
                &Account::at("a-1"),
                [opened("c-1"), AccountEvent::MoneyDeposited { amount: 40, balance_after: 40 }],
            )
            .provide(CurrentActor::Customer("c-1"))
    };
    sam()
        .read(AccountSummary, "a-1", WithBalance(40))
        .peek(AccountCard, "a-1", FrozenIs(false))
        .check_on(&in_memory());
    let read = sam().read(AccountSummary, "a-1", WithBalance(41)).outcome_on(&in_memory());
    assert_snapshot!(
        "a_read_pattern_that_does_not_match",
        read.expect_err("the balance is 40").reason()
    );
    let peek = sam().peek(AccountCard, "a-1", FrozenIs(true)).outcome_on(&in_memory());
    assert_snapshot!(
        "a_peek_pattern_that_does_not_match",
        peek.expect_err("the card is not frozen").reason()
    );
}
