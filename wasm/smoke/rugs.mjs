// Rug #2: WASM <-> JS callback hostility, synchronous reentrancy without poisoning,
// weird thrown values, boundary numbers/strings, and memory stability over many runs.
import assert from "node:assert/strict";
import { createHost, defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";

const baseDef = {
  name: "RugModel",
  aggregates: [
    {
      name: "Box",
      initial: { value: 0 },
      commands: ["Put"],
      keyOf: (cmd) => cmd.id,
      decide: {
        Put: (_state, cmd) => [{ _tag: "Putted", value: cmd.value }],
      },
      evolve: {
        Putted: (_state, ev) => ({ value: ev.value }),
      },
    },
  ],
};

const put = (id, value = 1) => ({ _tag: "Put", id, value });

export const run = async () => {
  await check("synchronous reentrancy from decide/evolve/view/tracer/meter throws INVALID without poisoning the WASM instance", async () => {
    let host;
    const seen = [];
    const probe = (label) => {
      if (!host) return;
      for (const [op, fn] of [
        ["send", () => host.send(put("b", 2))],
        ["state", () => host.state("Box", "a")],
        ["setClock", () => host.setClock(Date.parse("2026-01-02T00:00:00Z"))],
        ["close", () => host.close()],
      ]) {
        try {
          fn();
          throw new Error(`${label} -> ${op} unexpectedly succeeded`);
        } catch (err) {
          seen.push([label, op, err?.code]);
          assert.equal(err?.code, "INVALID", `${label} -> ${op} threw ${err}`);
        }
      }
    };

    const Reentrant = defineModel({
      name: "Reentrant",
      aggregates: [
        {
          name: "Box",
          initial: { value: 0 },
          commands: ["Put"],
          keyOf: (cmd) => cmd.id,
          decide: {
            Put: (_state, cmd) => {
              probe("decide");
              return [{ _tag: "Putted", value: cmd.value }];
            },
          },
          evolve: {
            Putted: (_state, ev) => {
              probe("evolve");
              return { value: ev.value };
            },
          },
        },
      ],
      views: [
        {
          name: "Mirror",
          from: ["Box"],
          initial: { value: 0 },
          evolve: {
            Putted: (_s, ev) => {
              probe("view.evolve");
              return { value: ev.value };
            },
          },
        },
      ],
    });

    const tracer = {
      start: () => {
        probe("tracer.start");
        return { traceId: "t", spanId: "s", sampled: true };
      },
      attribute: () => {},
      event: () => {},
      end: () => {},
    };
    const meter = {
      add: () => probe("meter.add"),
      record: () => {},
    };

    host = createHost(Reentrant, { tracer, meter });
    const receipt = host.send(put("a", 7));
    assert.equal(receipt.ok, true);
    assert.ok(seen.length >= 16);
    assert.equal(host.state("Box", "a").value, 7);
    assert.equal(host.view("Mirror", "a").value, 7);
    host.close();

    // Instance is NOT poisoned: runStory still works cleanly afterward.
    const model = defineModel(baseDef);
    const outcome = await runStory(model, {}, [
      { _tag: "When", command: put("ok", 9) },
      { _tag: "Then", aggregate: "Box", id: "ok", events: [{ _tag: "Putted", value: 9 }] },
      { _tag: "State", aggregate: "Box", id: "ok", expected: { value: 9 } },
    ]);
    assert.equal(outcome.ok, true, JSON.stringify(outcome));
  });

  await check("callbacks throwing non-Error values (null, undefined, primitive, Symbol, cycle, throwing Proxy) are handled cleanly", async () => {
    const cycle = {};
    cycle.self = cycle;
    const throwingProxy = new Proxy(
      {},
      {
        get() {
          throw new Error("proxy getter boom");
        },
      },
    );
    const payloads = [null, undefined, 123, "plain string", Symbol("sym"), cycle, throwingProxy];
    for (const bad of payloads) {
      const model = defineModel({
        name: "Thrower",
        aggregates: [
          {
            name: "Box",
            initial: { value: 0 },
            commands: ["Put"],
            keyOf: (cmd) => cmd.id,
            decide: {
              Put: () => {
                throw bad;
              },
            },
            evolve: {
              Putted: (s) => s,
            },
          },
        ],
      });
      const host = createHost(model);
      assert.throws(() => host.send(put("x", 1)), (err) => err && typeof err.message === "string");
      host.close();
    }
  });

  await check("boundary JS numbers (-0, MAX_SAFE_INTEGER+1, BigInt) and unpaired UTF-16 surrogates do not trap WASM", async () => {
    const model = defineModel(baseDef);
    const host = createHost(model);
    assert.equal(host.send(put("neg-zero", -0)).ok, true);
    assert.equal(host.send(put("surrogate", "\uD800")).ok, true);
    assert.throws(() => host.send(put("bigint", BigInt(1))), (err) => err instanceof Error);
    assert.throws(() => host.setClock(Number.MAX_SAFE_INTEGER + 1), (err) => err.code === "INVALID");
    assert.throws(() => host.advance(-0.5), (err) => err.code === "INVALID");
    host.close();
  });

  await check("1000 story + host cycles stay responsive without poisoning or crashing", async () => {
    const model = defineModel(baseDef);
    for (let i = 0; i < 1000; i++) {
      const host = createHost(model);
      const r = host.send(put(`k-${i}`, i));
      assert.equal(r.ok, true);
      await host.settle();
      assert.equal(host.state("Box", `k-${i}`).value, i);
      host.close();
    }
  });
};
