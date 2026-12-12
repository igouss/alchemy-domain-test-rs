// The upstream test files this harness runs, grouped as vitest projects. Paths are relative
// to ALCHEMY_REPO. Shared by vitest.config.ts, scripts/report.mjs and scripts/count-wasm.mjs.
// What becomes of every other upstream test is in ../upstream.toml and ./traced/.
//
// suite "story" runs by default. suite "verify" (Verify / Explore / Prove, slow, needs
// z3 and upstream's source prover) runs with SUITE=verify or SUITE=all; see README.

export const projects = [
  {
    // Upstream runs these with its Bun runner (alchemy-test, default timeout 120s).
    name: "integration-domain",
    suite: "story",
    dir: "packages/integration-tests/test/Domain",
    timeout: 120_000,
    files: [
      "Story.test.ts",
      "StoryOrder.test.ts",
      "Saga.test.ts",
      "Schedule.test.ts",
      "Books.test.ts",
      "Key.test.ts",
      "Projection.test.ts",
      "Query.test.ts",
      "Telemetry.test.ts",
      "Rewrite.test.ts",
      "Vault.test.ts",
      "DecisionApi.test.ts",
    ],
  },
  {
    // examples/*/packages/domain: plain vitest + @effect/vitest.
    name: "examples-story",
    suite: "story",
    dir: "examples",
    timeout: 30_000,
    files: [
      "cloudflare-domain/packages/domain/test/Bank.story.test.ts",
      "cloudflare-domain/packages/domain/test/Address.test.ts",
      "cluster-domain/packages/domain/test/Bank.story.test.ts",
    ],
  },
  {
    // packages/domain/vitest.config.ts: testTimeout 30s.
    name: "domain-verify",
    suite: "verify",
    dir: "packages/domain/test",
    timeout: 30_000,
    files: [
      // import Story (and Verify / Explore / Prove)
      "Histories.test.ts",
      "Verify.test.ts",
      "Walks.test.ts",
      "Relation.test.ts",
      "Decision.test.ts",
      "Time.test.ts",
      "Sealed.test.ts",
      "Assure.test.ts",
      // Verify / Explore without Story
      "Eventually.test.ts",
      "Guards.test.ts",
      "Faults.test.ts",
      "Nodes.test.ts",
      "Reading.test.ts",
      "Syntax.test.ts",
      "Waiting.test.ts",
      "Transitions.test.ts",
    ],
  },
  {
    name: "examples-verify",
    suite: "verify",
    dir: "examples",
    timeout: 30_000,
    files: [
      "cloudflare-domain/packages/domain/test/Bank.verify.test.ts",
      "cloudflare-domain/packages/domain/test/Bank.explore.test.ts",
      "cloudflare-domain/packages/domain/test/Consumer.test.ts",
    ],
  },
];
