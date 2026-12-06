Up: [conformance/RESULTS.md](../../RESULTS.md)

## (e) Unrelated to Story

- DecisionApi.test.ts "plain HTTP takes its input as the body": `ReferenceError: Bun is not defined`. It needs the Bun runtime, and fails the same way on upstream.
- Query.test.ts "pages by cursor, and clamps take to the declared maximum" fails on upstream (version skew between the HEAD test and the beta.88 package). On wasm it passes: the port follows the HEAD test.
