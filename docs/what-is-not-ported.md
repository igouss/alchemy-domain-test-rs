Up: [README.md](../README.md)

## What is not ported

What upstream has that the port does not is in one of three lists:

- [Planned](not-ported-planned.md): features to build, each a gain for a DDD test, in the order they are
  planned. They are missing, not shortcuts taken in what is ported.
- [Not applicable to a Rust test library](not-ported-not-applicable.md): what serves a deployed application
  rather than its tests: transports, front ends, platforms, deploys and production keys.
- [Rust idioms](not-ported-rust-idioms.md): what the port does the way Rust does it, or where it differs on purpose.

Every case of upstream's tests in scope passes on the wasm runtime, or is traced to the Rust tests that pin it,
to a phrase of one of the lists, or both (`conformance/traced/`); a file every case of which is not ported for one
reason is traced whole (`conformance/upstream.toml`). `cargo xtask gates full` holds each phrase to exactly one list,
and a planned one to exactly one step of the plan, and counts the cases each list and each step holds
([xtask/traced.md](../xtask/traced.md)).

Of upstream's definition checks (DefinitionError.ts), those with something to check here are ported: at build
where upstream checks at build (`DuplicateName`, `DuplicateDefinition`, `UnknownSource`, `ConsumesItself`,
`NoEmitter`, `UnknownStream`, `TwoWriters`, `ImplementedTwice`, `UnknownRead`, `UnknownAggregate`,
`UnknownWait`, `NotInModel`, `UnvalidatedRead` (of a model defined at run time: a typed guarded view without
its validator does not compile); `MissingRewriteHandler` as a run builds its handlers) and as a defect where
upstream dies (`UndeclaredDecision`, `UnreadRecord`, `UndeclaredEvent`, `UndeclaredEmit`, `UnlistedRewrite`,
`InvalidRewrite`, `ForeignAppend`). <!-- test: tests/stories/failures/definitions.rs::a_declaration_lists_every_problem --> Two are about a JavaScript definition's shape, and the binding has them:
`UnmatchedRoute` as `defineModel` reads the view (a typed view's routes are values its `key_of` answers, not
handler maps), and `UnhandledCommand` when the command is sent (a typed aggregate decides each command it lists
by its `Decides` impl): the command dies with it, as upstream's does (Kernel.ts), through `Exit::Die` from a
`CommandSpec`'s `decide`. The others are in the lists.
