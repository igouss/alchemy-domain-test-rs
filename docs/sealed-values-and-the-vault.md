Up: [README.md](../README.md)

## Sealed values and the vault

`Sealed<T>` wraps personal data under one subject's key. `decide`, `evolve`, views, and projections carry it
without reading it; server code opens it where it is served (`Ask::open`, `Effects`, `World`). Shredding the
subject's key renders every copy unreadable without altering stored events. <!-- test: tests/history/vault/sealing.rs::shredding_a_subjects_key_leaves_every_copy_unreadable_and_changes_no_event -->

- **Automatic sealing:** the runtime seals every plain value in a command on arrival and when scheduled (via
  `#[derive(Message)]` visiting nested fields), so `decide` and everything after it see only sealed values. <!-- test: tests/history/vault/notebooks.rs::every_plain_value_a_command_carries_is_sealed_wherever_it_is --> <!-- test: tests/history/vault/sealing.rs::a_scheduled_command_is_stored_sealed -->
- **Unsealed guard:** any plain `Sealed<T>` reaching an event, rewrite, roll-up, view emission, or stream outside
  a command is never stored and kills the producer. <!-- test: tests/history/vault/sealing.rs::a_plain_value_that_reaches_an_event_outside_a_command_is_never_stored --> <!-- test: src/dynamic/binding/tests/sealing.rs::a_plain_value_anywhere_but_a_command_is_never_stored -->
- **Test vault:** stories use a deterministic non-encrypting vault (`Sealed::in_test(subject, value)`), and a
  shredded subject stays shredded even if sealed for again. <!-- test: tests/history/vault/sealing.rs::the_test_vault_seals_the_same_value_the_same_way_and_shreds --> <!-- test: tests/history/vault/server_code.rs::a_value_sealed_in_server_code_opens_until_its_key_is_shredded -->

See `examples/people` and `alchemy_domain_test::vault` rustdoc for code examples.
