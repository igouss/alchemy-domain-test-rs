Up: [conformance/RESULTS.md](../../RESULTS.md)

## How the tests were counted

Every test is counted exactly once, in one column.

**Passes are split by the shim's trace:**

- "ran on wasm": at least one story in the test reached the Rust runtime. In the trace that is `ranWasm: true`: `runStory` returned, or rejected while running (CALLBACK or PANIC).
- "never reached wasm": the test passed without that. These tests do not call the shim's story at all. They use upstream's own clients and hosts in the test body, or they check model construction, Api wiring or key stores. They exercise upstream only, and are listed under "Tests that never reached the runner".

**Checks against false passes:**

- No passing test has a story whose trace says `not-ported`. A swallowed not-ported death would show up here.
- Tests whose stories fail by design (`Effect.flip`) assert text from the Rust report, which the binding writes in upstream's dialect (see "(b) Wording" below). A few of those checks are loose, such as `toContain("TooBig")`.

**Failures:**

- **(a) not ported:** the story died with `not ported: <feature>`.
  - Hand-assigned exceptions, which fail on an assertion and not on the not-ported mechanism:
    - None in this run.
- **(b) wording, (c) behaviour, (d) binding/shim limit, (e) unrelated:** assigned by hand, by reading each failure against the Rust output. The lists are the sections below.

