Up: [conformance/docs/results/where-the-logic-runs.md](../where-the-logic-runs.md)

### Command

| logic | runs in | where |
| --- | --- | --- |
| what decides a command (an aggregate or a decision), and `nothing in the model decides C` | library (Rust) and binding (Rust) | src/dynamic/model/hosting.rs; src/model/mod.rs; src/wasm/def/commands.rs |
| encoding and decoding by the command's schema | shim (JS, upstream code) | shim/story/session.ts `encodeCommand`; blocks/deciders.ts `decodeCommand` |
| sealing what a command carries as it arrives | library (Rust): the runtime seals every command through its value (`Message::seal`); a JavaScript value's is the binding's JSON walk | src/runtime/decide/mod.rs `resolve`, effects/commands.rs; src/wasm/value.rs `JsVal`, src/wasm/sealed.rs |
| command ids, `Rejected`, `Replied`, an unasserted rejection | library (Rust) | src/runtime/decide/mod.rs; src/story/run/commands.rs, run/mod.rs |

