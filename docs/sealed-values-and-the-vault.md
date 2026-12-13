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
pub type Address = Sealed<Str>;

// The runtime seals every plain value a command carries as it arrives, before it is decided or stored:
// `#[derive(Message)]` visits every field, nested ones included (an `Option<Address>`, a `Vec<Address>`).
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(context = CurrentActor, rejection = NotYourAddress)]
pub struct SetAddress { pub customer_id: Str, pub address: Address }
# }
# fn served(ask: &Ask<'_>, address: &Sealed<Str>) -> Option<Str> {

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

- **Sealing.** The runtime seals every command as it arrives (`when`, a policy's or saga's `send`) and as it is
  scheduled (upstream's `settle`), so its `decide` and everything after see the sealed value. <!-- test: tests/history/vault/notebooks.rs::every_plain_value_a_command_carries_is_sealed_wherever_it_is --> <!-- test: tests/history/vault/sealing.rs::a_scheduled_command_is_stored_sealed --> A command needs no
  code for it: `Message::seal` visits every field (`#[derive(Message)]` writes it; each field's type is a
  `Message` too), and only the runtime has a `Seal` to hand it. <!-- test: tests/history/vault/notebooks.rs::every_plain_value_a_command_carries_is_sealed_wherever_it_is -->
- **Unsealed.** An event that holds a value still plain, made with `Sealed::plain` anywhere but in a command, is
  never stored (upstream's `Unsealed`, as its Kernel encodes an event): not on a commit (a command's, a
  decision's, a `given` step's), a rewrite's replacement or a roll-up, nor in a view's emitted events or a
  projection's stream. <!-- test: tests/history/vault/sealing.rs::a_plain_value_that_reaches_an_event_outside_a_command_is_never_stored --> <!-- test: tests/history/vault/notebooks.rs::an_event_that_holds_a_value_made_plain_outside_a_command_is_never_stored --> What recorded it dies with `Unsealed: AddressSet holds a value for c-1 that was never
  sealed: seal it with the Vault, or send it in a command`, rendered as an undeclared event is: `When: Unsealed:
  ...`, `Given: ...`, `Rewrite: ...`, `Compact: ...`, a policy's or projection's `... died: Unsealed: ...`, a
  saga's run that dies with it, a view's `a policy or projection failed: Unsealed: ...`. <!-- test: src/dynamic/binding/tests/sealing.rs::a_plain_value_anywhere_but_a_command_is_never_stored --> <!-- test: tests/history/vault/notebooks.rs::a_saga_whose_command_records_a_plain_value_dies -->
- **The story's vault** is upstream's `VaultTest`: it encrypts nothing, so a value always seals the same way and a
  story expects it with `Sealed::in_test(subject, value)`. <!-- test: tests/history/vault/sealing.rs::the_test_vault_seals_the_same_value_the_same_way_and_shreds --> A `Sealed` shows how it is held:
  `Sealed { subject: "c-1", clear: "1 Main St" }`, or `plain` before a command carried it in. <!-- test: tests/history/vault/server_code.rs::a_sealed_value_shows_its_subject_and_how_it_is_held -->
- **Opening**: `Ask::open` in a query, `Effects::open` in a policy or saga, `World::vault()` for a model rule. A
  plain value opens as it is; a sealed one opens until its subject is shredded. <!-- test: tests/history/vault/server_code.rs::a_value_sealed_in_server_code_opens_until_its_key_is_shredded --> `Effects::seal(subject, value)`
  seals in server code (upstream's `vault.seal`), and `Effects::settle(value)` seals each value a message carries
  still plain, as the runtime seals a command as it arrives (upstream's `settle`, Model.ts, over its internal
  `vault.settle`). <!-- test: tests/history/vault/server_code.rs::settling_seals_each_plain_value_and_keeps_a_sealed_one -->
- **Shredding**: `Effects::shred(subject)` (a step of its own in a saga), or the story's `shred` step. A subject
  sealed for again stays shredded, as in `VaultTest`. <!-- test: tests/history/vault/server_code.rs::a_value_sealed_in_server_code_opens_until_its_key_is_shredded -->

