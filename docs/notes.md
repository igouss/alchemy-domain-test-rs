Up: [README.md](../README.md)

## Notes

- The crate's one dependency is `alchemy-domain-derive` (feature `derive`, on by default), a proc-macro crate
  on syn; without it, implement `Message` by hand (`tag`, and `seal`/`unsealed`, which hand
  each field on to the same methods, or do nothing for a value that holds nothing sealed). Proofs need the
  separate `alchemy-domain-prove` crate, which needs z3.
- The runtime, the story runner and `Verify` run on one erased layer, `alchemy_domain_test::dynamic` (see
  "Models defined at run time").
- Messages (events, commands, states, rejections, replies, inputs and outputs) derive
  `Clone, Debug, PartialEq, Message`: a story compares them with `==`, prints them with `{:?}`, and names them
  by their tag, which `#[derive(Message)]` makes an enum's variant (listed as its `VariantTags`, which
  `variants!` checks the variants it names against) or a struct's name, unless `#[message(tag = "..")]`
  on it gives another (as serde's `rename`: `#[message(tag = "TrialStarted")] Started`). The standard library's
  types are messages too, tagged by their type (`String`, `Vec`, `BTreeMap`, `()`) or variant (`Some`, `Ok`).
  Every field of a derived message is a message, so the runtime finds the sealed values it holds.
- Where the TypeScript original matches a state or a call's arguments field by field, pass a pattern (`Matches`)
  or a closure: `state_is(&account, |state| state.balance == 70)`, `call(|score: &Score| score.amount == 2000)`.
- The runtime is single-threaded and needs no async executor: `check_on(&driver)` runs on the calling thread.
  Use `story.run_on(&driver).await` under your own executor when an adapter needs its reactor.
