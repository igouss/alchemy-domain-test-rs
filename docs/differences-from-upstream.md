Up: [CHANGELOG.md](../CHANGELOG.md)

## Differences from upstream

What 0.1.0 does differently from upstream, in short. [What is not ported](what-is-not-ported.md) lists each
difference, and [Beyond upstream](beyond-upstream.md) what the port adds.

- Rust types are the schema: no Schema values, JSON forms, tag decoding or key schemas, and the definition
  checks about them are not ported. Keys are strings.
- Not ported: Apis, CLIs, MCP tools, AI blocks, hosting on a platform (Durable Objects, a deployed server),
  `TwoPhase`, the live vault, projection `Options` (`version`, `batch`), query `atLeast`, middleware (a command
  or a query declares the request context it would provide),
  live reads of a view or a stream (`watch`, `events`), and the prover of decisions, relations, rewrites and
  compactions (those are checked, not proved). See "What is not ported".
- A step, a send, a query or a read made without the request context it declares dies as it runs, naming it;
  upstream refuses it at compile time. See "What is not ported".
- `Verify` sends the command values it is given rather than values a solver picks from the code, and runs
  every policy (no `allow.skipped`); a search whose budget runs out fails.
- Beyond upstream: drivers, `App`, black-box stories on any driver, `holds` and `Probe`, and
  `Verify::driver`. See "Beyond upstream".
- `Int` arithmetic that overflows or divides by zero panics with a message of its own ("Int addition
  overflowed"), the same on a concrete value and in a proof.
- A wasm number past ±(2^53 − 1) is an `INVALID` error rather than a rounded or clamped value.
