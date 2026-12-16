Up: [README.md](../README.md)

## Sealed values and the vault

A field that identifies someone is a `Sealed<T>` (upstream's `Domain.Sealed`, Vault.ts): a value sealed under one
subject's key. `decide`, `evolve`, views and projections carry it and cannot read it; it opens where it is served,
and shredding the subject's key leaves every copy unreadable without changing a stored event. <!-- test: tests/history/vault/sealing.rs::shredding_a_subjects_key_leaves_every_copy_unreadable_and_changes_no_event --> The people model
(`examples/people`, the `people-domain` crate) keeps a customer's address so:

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::query::Ask;
# use alchemy_domain_test::vault::Sealed;
# use people_domain::{ContactDetails, ContactEvent, CurrentActor, CustomerAddress, NotYourAddress, OfCustomer, SetAddress, people};
# mod shown {
#     use alchemy_domain_test::prelude::*;
#     use alchemy_domain_test::vault::Sealed;
#     use people_domain::{CurrentActor, NotYourAddress};
pub type Address = Sealed<String>;

// The runtime seals every plain value a command carries as it arrives, before it is decided or stored:
// `#[derive(Message)]` visits every field, nested ones included (an `Option<Address>`, a `Vec<Address>`).
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = CurrentActor, rejection = NotYourAddress)]
pub struct SetAddress { pub customer_id: String, pub address: Address }
# }
# fn served(ask: &Ask<'_>, address: &Sealed<String>) -> Option<String> {

// A query opens it where it serves it: `None` once the key is shredded.
ask.open(address)
# }
# async fn forget(cx: &Effects) {

// A saga forgets a customer; a story does the same with a step.
cx.shred("c-1").await;
# }
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {

// A client sends the value plain, with the subject whose key seals it.
let set_address = SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") };
let contact = ContactDetails::at("c-1");
Story::new()
    .provide(CurrentActor::Customer("c-1"))
    .when(set_address)
    .then(&contact, [ContactEvent::AddressSet { address: Sealed::in_test("c-1", "1 Main St") }])
    .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, Some("1 Main St"))
    .shred("c-1")
    .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, None)
    .check_on(&InMemory::new(people()?));
# Ok(())
# }
```


The runtime seals every command as it arrives and as it is scheduled (upstream's `settle`), so `decide` and
everything after it see only sealed values; a command needs no code for it, as `#[derive(Message)]` visits every
field and only the runtime holds a `Seal`. <!-- test: tests/history/vault/notebooks.rs::every_plain_value_a_command_carries_is_sealed_wherever_it_is --> <!-- test: tests/history/vault/sealing.rs::a_scheduled_command_is_stored_sealed -->
The converse is upstream's `Unsealed`: an event that holds a value made plain anywhere but in a command is never
stored, whatever records it (a commit, a rewrite, a roll-up, a view's emission, a projection's stream), and what
recorded it dies. <!-- test: tests/history/vault/sealing.rs::a_plain_value_that_reaches_an_event_outside_a_command_is_never_stored --> <!-- test: src/dynamic/binding/tests/sealing.rs::a_plain_value_anywhere_but_a_command_is_never_stored -->

A story's vault is upstream's `VaultTest`: it encrypts nothing, so a value always seals the same way, and a story
expects it with `Sealed::in_test(subject, value)`. <!-- test: tests/history/vault/sealing.rs::the_test_vault_seals_the_same_value_the_same_way_and_shreds --> Server code opens a value where it serves it (a query's
`Ask`, a policy's or saga's `Effects`, a rule's `World`), and seals or shreds through `Effects` too; a subject
sealed for again after a shred stays shredded, as in `VaultTest`. <!-- test: tests/history/vault/server_code.rs::a_value_sealed_in_server_code_opens_until_its_key_is_shredded -->
