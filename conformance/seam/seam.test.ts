// Proves the IMPL switch: with IMPL=wasm "@alchemy.run/domain/Story" is shim/Story.ts,
// with IMPL=upstream it is the npm package's module, and in both cases the Story the
// tests get is the same object upstream's own Verify imports (one module instance).
import * as Imported from "@alchemy.run/domain/Story";
import * as Real from "@upstream/domain/Story";
import * as Domain from "@alchemy.run/domain";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { describe, expect, it } from "vitest";

// A one-aggregate model, to prove where a story runs.
class Incremented extends Domain.Event("Incremented", { by: Schema.Number, total: Schema.Number }) {}
class Increment extends Domain.Command("Increment", {
  input: { id: Schema.String, by: Schema.Number },
  events: [Incremented],
  reply: { total: Schema.Number },
}) {}
class Counter extends Domain.Aggregate("Counter", {
  id: Schema.String,
  state: Schema.Struct({ total: Schema.Number }),
  initial: { total: 0 },
  commands: [Increment],
  keyOf: (command) => command.id,
  decide: { Increment: (s, c) => [new Incremented({ by: c.by, total: s.total + c.by })] },
  evolve: { Incremented: (_, e) => ({ total: e.total }) },
  reply: { Increment: (s) => ({ total: s.total }) },
}) {}
class Counters extends Domain.Model("Counters", { aggregates: [Counter] }) {}
const c1 = Counter.ref("c-1");
const run = (...steps: ReadonlyArray<any>) => Effect.runPromiseExit((Imported.Story.make(Counters) as any)(...steps));

const impl = process.env.IMPL ?? "wasm";

describe("seam", () => {
  const marker = (Imported as Record<string, unknown>).conformanceShim;

  // The shim exports `conformanceShim` ("wasm" for the wasm-backed runner).
  it(`resolves @alchemy.run/domain/Story per IMPL=${impl}`, () => {
    if (impl === "wasm") expect(marker).toBe("wasm");
    else expect(marker).toBeUndefined();
  });

  // Only while the module is upstream's (IMPL=upstream, or the placeholder shim): one instance.
  it.runIf(impl === "upstream" || marker === "placeholder")("re-exports the one upstream Story module", () => {
    expect(Imported.Story).toBe(Real.Story);
    expect(Imported.Story.make).toBe(Real.Story.make);
  });

  it("@upstream/domain/Story is the npm lib/Story.js that Verify imports", async () => {
    const viaFile = await import(
      /* @vite-ignore */ new URL("../node_modules/@alchemy.run/domain/lib/Story.js", import.meta.url).href
    );
    expect(viaFile.Story).toBe(Real.Story);
  });

  it("@alchemy.run/domain main entry does not export Story", async () => {
    const main = await import("@alchemy.run/domain");
    expect("Story" in main).toBe(false);
  });

  // Under IMPL=wasm a story runs on the wasm-compiled Rust runtime: the shim counts each run
  // it hands to it, and a failure is the Rust library's report, written in the binding's
  // upstream dialect (JSON with its _tag on the expected and actual lines, a brief form in
  // the step list) and ending with the Rust report's "events so far".
  it.runIf(impl === "wasm")("a story runs on the wasm runtime, and fails with the Rust report", async () => {
    const runs = (Imported as any).wasmRuns as { finished: number };
    const before = runs.finished;
    const passed = await run(
      Imported.Story.when(new Increment({ id: c1.id, by: 2 })),
      Imported.Story.then(c1, new Incremented({ by: 2, total: 2 })),
      Imported.Story.replied({ total: 2 }),
    );
    expect(Exit.isSuccess(passed)).toBe(true);
    expect(runs.finished).toBe(before + 1);
    const failed = await run(
      Imported.Story.given(c1, new Incremented({ by: 2, total: 2 })),
      Imported.Story.when(new Increment({ id: c1.id, by: 3 })),
      Imported.Story.then(c1, new Incremented({ by: 3, total: 6 })),
    );
    expect(runs.finished).toBe(before + 2);
    expect(Exit.isFailure(failed)).toBe(true);
    const failure = Exit.isFailure(failed) ? (failed.cause as any).reasons?.[0]?.error ?? JSON.stringify(failed.cause) : undefined;
    expect(failure?._tag).toBe("StoryFailure");
    expect(failure.reason).toContain('expected [{"_tag":"Incremented","by":3,"total":6}]');
    expect(failure.reason).toContain('actual   [{"_tag":"Incremented","by":3,"total":5}]');
    expect(failure.message).toContain("Then       Counter/c-1: expected Incremented { by: 3, total: 6 }");
    expect(failure.message).toContain("events so far");
  });

  // Under IMPL=upstream the same wrong story fails with upstream's wording: the check above
  // tells the two runners apart.
  it.runIf(impl === "upstream")("the upstream runner prints the _tag inside JSON", async () => {
    const failed = await run(
      Imported.Story.given(c1, new Incremented({ by: 2, total: 2 })),
      Imported.Story.when(new Increment({ id: c1.id, by: 3 })),
      Imported.Story.then(c1, new Incremented({ by: 3, total: 6 })),
    );
    expect(Exit.isFailure(failed)).toBe(true);
    expect(JSON.stringify(failed)).toContain('_tag');
    const failure = Exit.isFailure(failed) ? (failed.cause as any).reasons?.[0]?.error : undefined;
    expect(failure?.reason).toContain('{"_tag":"Incremented","by":3,"total":6}');
  });
});
