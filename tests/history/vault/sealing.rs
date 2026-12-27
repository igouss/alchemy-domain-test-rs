//! Vault.test.ts's stories: a command is sealed before it is stored, sent again it answers its
//! first receipt, a scheduled one is stored sealed, and shredding leaves every copy unreadable.

use super::customers::*;
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::block::StreamRef;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{Aggregate, InMemory, Story, story};
use std::time::Duration;

fn sam() -> Ref<Customer> {
    Customer::at("c-1")
}

fn sealed(subject: &str, name: &str) -> Sealed<String> {
    Sealed::in_test(subject, name)
}

fn plain(subject: &str, name: &str) -> Sealed<String> {
    Sealed::plain(subject, name)
}

/// Upstream: Vault.test.ts.
#[test]
#[story]
fn the_test_vault_seals_the_same_value_the_same_way_and_shreds() {
    Story::new()
        .when(Register { id: "c-1", name: plain("c-1", "Sam") })
        .then(sam(), [CustomerEvent::Registered { name: sealed("c-1", "Sam") }])
        .view(Card, "c-1", CardState { name: Some(sealed("c-1", "Sam")), renames: 0 })
        .query(WhoIs, Whose { id: "c-1" }, Named { name: Some("Sam") })
        .shred("c-1")
        .query(WhoIs, Whose { id: "c-1" }, Named { name: None })
        // The events are what they were.
        .state(sam(), CustomerState { name: Some(sealed("c-1", "Sam")) })
        .check_on(&InMemory::new(customers()));
}

/// Upstream: Vault.test.ts.
#[test]
#[story]
fn a_sealed_command_sent_again_with_the_same_id_and_input_answers_its_first_receipt() {
    Story::new()
        .when_as("r-1", Register { id: "c-1", name: plain("c-1", "Sam") })
        .then(sam(), [CustomerEvent::Registered { name: sealed("c-1", "Sam") }])
        .when_as("r-1", Register { id: "c-1", name: plain("c-1", "Sam") })
        .then_nothing(sam())
        // Changed plaintext under the same id is another input.
        .when_as("r-1", Register { id: "c-1", name: plain("c-1", "Samuel") })
        .reused("r-1")
        .then_nothing(sam())
        // A value sealed for another subject is another input.
        .when_as("r-1", Register { id: "c-1", name: plain("c-2", "Sam") })
        .reused("r-1")
        .then_nothing(sam())
        .check_on(&InMemory::new(customers()));
}

#[test]
#[story]
fn a_shredded_subject_refuses_new_plain_commands_until_shredded_for_reuse() {
    let model = InMemory::new(customers());
    let failed = Story::new()
        .when_as("r-1", Register { id: "c-1", name: plain("c-1", "Sam") })
        .then(sam(), [CustomerEvent::Registered { name: sealed("c-1", "Sam") }])
        .shred("c-1")
        .when(Rename { id: "c-1", name: plain("c-1", "Sammy") })
        .outcome_on(&model)
        .expect_err("a shredded subject refuses new plain values");
    assert_eq!(
        failed.reason(),
        "When: SubjectShredded: c-1 was shredded, and nothing is sealed for a shredded subject: shred with { reuse: true } when the subject may come back"
    );
    assert_eq!(
        failed.events(),
        [(StreamRef::aggregate("Customer", "c-1"), vec!["Registered".to_string()])]
    );

    let host = Host::builder(customers()).build().expect("a host");
    host.send_with(
        Register { id: "c-1", name: plain("c-1", "Sam") },
        alchemy_domain_test::host::SendOptions::id("r-1"),
    )
    .expect("registered");
    host.shred("c-1").expect("shredded");
    assert_eq!(
        host.send(Rename { id: "c-1", name: plain("c-1", "Sammy") }).unwrap_err().to_string(),
        "SubjectShredded: c-1 was shredded, and nothing is sealed for a shredded subject: shred with { reuse: true } when the subject may come back"
    );
    assert_eq!(
        host.schedule(Rename { id: "c-1", name: plain("c-1", "Sammy") }, Duration::from_secs(1))
            .unwrap_err()
            .to_string(),
        "SubjectShredded: c-1 was shredded, and nothing is sealed for a shredded subject: shred with { reuse: true } when the subject may come back"
    );
    assert_eq!(host.version(sam()).unwrap(), 1);

    host.shred_for_reuse("c-1").expect("shredded for reuse");
    assert_eq!(
        host.send_with(
            Register { id: "c-1", name: plain("c-1", "Sam") },
            alchemy_domain_test::host::SendOptions::id("r-1"),
        )
        .unwrap_err()
        .to_string(),
        "CommandIdReused: the command id r-1 was sent before with another command"
    );

    Story::new()
        .when_as("r-1", Register { id: "c-1", name: plain("c-1", "Sam") })
        .then(sam(), [CustomerEvent::Registered { name: sealed("c-1", "Sam") }])
        .shred_for_reuse("c-1")
        .when_as("r-1", Register { id: "c-1", name: plain("c-1", "Sam") })
        .reused("r-1")
        .when(Rename { id: "c-1", name: plain("c-1", "Sammy") })
        .then(sam(), [CustomerEvent::Renamed { name: sealed("c-1", "Sammy").reused(1) }])
        .query(WhoIs, Whose { id: "c-1" }, Named { name: Some("Sammy") })
        .check_on(&model);
}

/// Upstream: Vault.test.ts.
#[test]
#[story]
fn shredding_a_subjects_key_leaves_every_copy_unreadable_and_changes_no_event() {
    let alex = Customer::at("c-2");
    Story::new()
        .when(Register { id: "c-1", name: plain("c-1", "Sam") })
        .then(sam(), [CustomerEvent::Registered { name: sealed("c-1", "Sam") }])
        .when(Rename { id: "c-1", name: plain("c-1", "Samuel") })
        .then(sam(), [CustomerEvent::Renamed { name: sealed("c-1", "Samuel") }])
        .when(Register { id: "c-2", name: plain("c-2", "Alex") })
        .then(&alex, [CustomerEvent::Registered { name: sealed("c-2", "Alex") }])
        .query(WhoIs, Whose { id: "c-1" }, Named { name: Some("Samuel") })
        .shred("c-1")
        .then_nothing(sam())
        .query(WhoIs, Whose { id: "c-1" }, Named { name: None })
        .state(sam(), CustomerState { name: Some(sealed("c-1", "Samuel")) })
        // The card's copy was sealed under the same key: it stays as it was.
        .view(Card, "c-1", CardState { name: Some(sealed("c-1", "Samuel")), renames: 1 })
        // Another subject's key is untouched.
        .query(WhoIs, Whose { id: "c-2" }, Named { name: Some("Alex") })
        .check_on(&InMemory::new(customers()));
}

/// Upstream: Vault.test.ts.
#[test]
#[story]
fn a_scheduled_command_is_stored_sealed() {
    let host = Host::builder(customers()).build().expect("a host");
    host.send(Register { id: "c-1", name: plain("c-1", "Sam") }).expect("registered");
    let later = Duration::from_millis(50);
    host.schedule(Rename { id: "c-1", name: plain("c-1", "Samuel") }, later).expect("scheduled");
    host.advance(later);
    block_on(host.settle()).expect("the host settles");
    assert_eq!(
        host.view(Card, "c-1").unwrap(),
        Some(CardState { name: Some(sealed("c-1", "Samuel")), renames: 1 })
    );
    let named = host.query(WhoIs, Whose { id: "c-1" }).expect("WhoIs answers");
    assert_eq!(named, Named { name: Some("Samuel") });
}

/// Upstream: Vault.test.ts.
#[test]
#[story]
fn a_plain_value_that_reaches_an_event_outside_a_command_is_never_stored() {
    let failure = Story::new()
        .given(sam(), [CustomerEvent::Registered { name: plain("c-1", "Sam") }])
        .outcome_on(&InMemory::new(customers()))
        .expect_err("the given name is plain");
    assert_eq!(
        failure.reason(),
        "Given: Unsealed: Registered holds a value for c-1 that was never sealed: seal it with the Vault, or send it in a command"
    );
    assert_eq!(failure.events(), [(StreamRef::aggregate("Customer", "c-1"), Vec::new())]);
    // Sealed first, the same history is stored.
    Story::new()
        .given(sam(), [CustomerEvent::Registered { name: sealed("c-1", "Sam") }])
        .state(sam(), CustomerState { name: Some(sealed("c-1", "Sam")) })
        .check_on(&InMemory::new(customers()));
}
