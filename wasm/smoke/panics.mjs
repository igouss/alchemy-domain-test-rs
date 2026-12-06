// The package's exports, and a Rust panic, which leaves the module it happens in unusable: last.
import assert from "node:assert/strict";
import * as shipped from "../pkg/alchemy_domain_test_wasm.js";
import { defineModel } from "../pkg/alchemy_domain_test_wasm.js";
// The same binding built with the `test-panic` feature, which exports `testPanic`:
// a module of its own, which the panic check leaves unusable.
import * as panicking from "../pkg-test/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";
import { counters } from "./counters.mjs";

export const run = async () => {
  await check("the package exports nothing for tests: testPanic is only in the test-panic build", async () => {
    assert.equal("testPanic" in shipped, false);
    assert.equal(typeof panicking.testPanic, "function");
    // Everything else the package exports, the test build does too.
    assert.deepEqual(
      Object.keys(shipped).filter((name) => !(name in panicking)),
      [],
    );
  });

  // Last: a panic leaves the module it happens in unusable, and no other.
  await check("a Rust panic rejects the run with its message, and later calls say the module is unusable", async () => {
    const model = panicking.defineModel({
      ...counters,
      policies: [{ name: "Panics", from: "Counter", react: () => panicking.testPanic("a test panic") }],
    });
    await assert.rejects(
      panicking.runStory(model, {}, [{ _tag: "When", command: { _tag: "Increment", id: "c-1", by: 1 } }]),
      (error) => {
        console.log(error.message);
        return error.code === "PANIC" && error.message.includes("a test panic");
      },
    );
    assert.throws(
      () => panicking.defineModel(counters),
      (error) => error.code === "PANIC" && /cannot be used again/.test(error.message),
    );
    // The package's own module is another instance: still usable.
    assert.equal(defineModel(counters).name, "Counters");
  });
};
