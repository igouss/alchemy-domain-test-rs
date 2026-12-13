Up: [README.md](../README.md)

## Notes

- The crate's one dependency by default is `alchemy-domain-derive` (feature `derive`), a proc-macro crate
  on syn; without it, implement `Message` by hand (`tag`, and `seal`/`unsealed`, which hand
  each field on to the same methods, or do nothing for a value that holds nothing sealed). Proofs need the
  `prove` feature, which needs z3.
- The runtime, the story runner and `Verify` run on one erased layer, the crate-private `dynamic` (see
  "The engine underneath" in [wasm/README.md](../wasm/README.md)).
- Messages (events, commands, states, rejections, replies, inputs and outputs) derive
  `Clone, Debug, PartialEq, Message`: a story compares them with `==`, prints them with `{:?}`, and names them
  by their tag, which `#[derive(Message)]` makes an enum's variant (listed as its `Message::VARIANTS`, which
  `variants!` checks the variants it names against) or a struct's name, unless `#[message(tag = "..")]`
  on it gives another (as serde's `rename`: `#[message(tag = "TrialStarted")] Started`). <!-- test: tests/stories/messages.rs::a_struct_is_tagged_with_its_name --> <!-- test: tests/stories/messages.rs::a_tag_given_apart_from_the_name_is_the_tag_and_variants_name_the_variant --> The standard library's
  types are messages too, tagged by their type (`String`, `Vec`, `BTreeMap`, `()`) or variant (`Some`, `Ok`). <!-- test: tests/stories/messages.rs::library_types_are_tagged_by_their_type_or_variant -->
  Every field of a derived message is a message, so the runtime finds the sealed values it holds. <!-- test: tests/history/vault/notebooks.rs::every_plain_value_a_command_carries_is_sealed_wherever_it_is --> <!-- test: tests/stories/messages.rs::a_message_names_the_subject_of_its_first_plain_value_in_any_field -->
- Where the TypeScript original matches a state or a call's arguments field by field, pass a pattern (`Matches`):
  `call(OfAccount("a-1"))`. <!-- test: tests/bank/fraud.rs::a_call_step_matches_a_call_by_the_fields_its_pattern_names --> A state also takes a closure: `state_is(&account, |state| state.balance == 70)`.
- The runtime is single-threaded and needs no async executor: `check_on(&driver)` runs on the calling thread. <!-- test: tests/stories/story/real_calls.rs::a_real_call_answered_from_another_thread_runs_on_the_thread_that_checks_the_story -->
  Use `story.run_on(&driver).await` under your own executor when an adapter needs its reactor. <!-- test: tests/stories/specs/drivers.rs::an_app_that_awaits_drives_the_same_system_the_same_way -->
