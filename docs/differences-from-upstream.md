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
- A story's step made without the request context it declares does not compile, as upstream's; a story carries
  what it was provided last, and one that needs two contexts provides them as one value: their tuple, or a value that
  carries each. A host's send,
  query or read, and a dynamic story's, made without it dies as it runs, naming it: what a host's caller carries
  is laid over what the host provides, and only the run knows both.
- A saga declares the request contexts its run is started with (`#[saga(context = ..)]`), where upstream's handler
  requires them of the Layer it is built with: a story's `start` gives the run those of what it carries and nothing
  else of it, as upstream's run sees none of what a story provides; a run started without one dies before it runs.
- `Verify` sends the command values it is given rather than values a solver picks from the code, and runs
  every policy (no `allow.skipped`); a search whose budget runs out fails.
- Beyond upstream: drivers, `App`, black-box stories on any driver, `holds` and `Probe`, and
  `Verify::driver`. See "Beyond upstream".
- `Int` arithmetic that overflows or divides by zero panics with a message of its own ("Int addition
  overflowed"), the same on a concrete value and in a proof.
- A wasm number past ±(2^53 − 1) is an `INVALID` error rather than a rounded or clamped value.
