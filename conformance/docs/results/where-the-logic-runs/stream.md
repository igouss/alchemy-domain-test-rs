Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Stream

| logic | runs in | where |
| --- | --- | --- |
| the keyed append-only log, entries' seq, `Streamed` | library (Rust) | src/runtime/deliver/projections.rs; src/story/run/reads.rs |
| two writers, a stream not in the model (at build) | library (Rust) | src/dynamic/model/hosting.rs |
| reading a stream outside a step (`peek`, `watch`, `events`, `list`) | not ported: the shim dies `not ported` | shim/story/host/clients.ts `hostStreams` |

