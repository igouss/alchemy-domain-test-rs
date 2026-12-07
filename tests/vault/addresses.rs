//! The people model's addresses (upstream's cloudflare-domain
//! Address.test.ts): recorded sealed, opened where they are served, and
//! unreadable once their customer's key is shredded.

use alchemy_domain_test::prelude::*;
use people_domain::*;

/// Upstream: cloudflare-domain Address.test.ts "an address is recorded sealed, and stops opening once its key is shredded"
#[test]
#[story]
fn an_address_is_recorded_sealed_and_stops_opening_once_its_key_is_shredded() {
    let contact = ContactDetails::at("c-1");
    let sealed = Sealed::in_test("c-1", Str::new("1 Main St"));
    Story::new()
        .provide(CurrentActor::Customer("c-1"))
        .when(SetAddress {
            customer_id: "c-1",
            address: Sealed::plain("c-1", Str::new("1 Main St")),
        })
        .then(&contact, [ContactEvent::AddressSet { address: sealed.clone() }])
        .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, Some("1 Main St"))
        .shred("c-1")
        // The event and the state are what they were. Only the key is gone.
        .state(&contact, Contact { address: Some(sealed) })
        .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, None)
        .check_on(&InMemory::new(people()));
}

/// Upstream: cloudflare-domain Address.test.ts "an address sealed under someone else's key is refused"
#[test]
#[story]
fn an_address_sealed_under_someone_elses_key_is_refused() {
    let contact = ContactDetails::at("c-1");
    Story::new()
        .provide(CurrentActor::Customer("c-1"))
        .when(SetAddress {
            customer_id: "c-1",
            address: Sealed::plain("c-2", Str::new("2 Side St")),
        })
        .rejected(NotYourAddress)
        .then_nothing(&contact)
        .check_on(&InMemory::new(people()));
}

#[test]
#[story]
fn a_plain_value_is_not_what_the_vault_seals() {
    let contact = ContactDetails::at("c-1");
    let failure = Story::new()
        .when(SetAddress {
            customer_id: "c-1",
            address: Sealed::plain("c-1", Str::new("1 Main St")),
        })
        .then(
            &contact,
            [ContactEvent::AddressSet { address: Sealed::plain("c-1", Str::new("1 Main St")) }],
        )
        .outcome_on(&InMemory::new(people()))
        .expect_err("the stored address is sealed");
    assert_eq!(failure.step(), 2, "{failure}");
}

#[test]
#[story]
fn a_saga_shreds_a_key_and_nothing_sealed_for_the_subject_opens_again() {
    let set = |customer: &str, address: &str| ContactEvent::AddressSet {
        address: Sealed::in_test(customer, Str::new(address)),
    };
    Story::new()
        .given(&ContactDetails::at("c-1"), [set("c-1", "1 Main St")])
        .given(&ContactDetails::at("c-2"), [set("c-2", "2 Side St")])
        .start(ForgetCustomer, "c-1", ())
        .saga(ForgetCustomer, "c-1", SagaStatus::Completed(()))
        .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, None)
        // Another subject's key is untouched.
        .query(CustomerAddress, OfCustomer { customer_id: "c-2" }, Some("2 Side St"))
        .check_on(&InMemory::new(people()));
}
