// Services provided to decide, and the binding's own failures: a throwing policy or decide, and what
// is not ported.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";
import { counters, story } from "./counters.mjs";

export const run = async () => {
  await check("provided services reach decide", async () => {
    const model = defineModel({
      name: "Guarded",
      aggregates: [
        {
          name: "Lock",
          initial: {},
          commands: ["SetKey"],
          keyOf: (command) => command.id,
          decide: {
            SetKey: (_, command, cx) =>
              cx.services.Operator === "guest" ? { _tag: "NotAnOperator" } : [{ _tag: "KeySet", by: cx.services.Operator, at: cx.now }],
          },
          evolve: { KeySet: (state) => state },
        },
      ],
    });
    const at = Date.parse("2026-01-01T00:00:00Z");
    const outcome = await runStory(model, {}, [
      { _tag: "Provide", key: "Operator", value: "sam" },
      { _tag: "When", command: { _tag: "SetKey", id: "l-1" } },
      { _tag: "Then", aggregate: "Lock", id: "l-1", events: [{ _tag: "KeySet", by: "sam", at }] },
      { _tag: "Provide", key: "Operator", make: ({ command, refs }) => ({ ok: true, value: refs[0].id === command.id ? "guest" : "sam" }) },
      { _tag: "When", command: { _tag: "SetKey", id: "l-1" } },
      { _tag: "Rejected", rejection: { _tag: "NotAnOperator" } },
    ]);
    assert.deepEqual(outcome, { ok: true });
    // What a policy provides around its send travels with the command, over what the story provided.
    const relayed = defineModel({
      name: "Relayed",
      aggregates: [
        {
          name: "Lock",
          initial: {},
          commands: ["SetKey", "Ask"],
          keyOf: (command) => command.id,
          decide: {
            SetKey: (_, command, cx) => [{ _tag: "KeySet", by: cx.services.Operator ?? null }],
            Ask: () => [{ _tag: "Asked" }],
          },
          evolve: { KeySet: (state) => state, Asked: (state) => state },
        },
      ],
      policies: [
        {
          name: "Relay",
          from: "Lock",
          on: ["Asked"],
          react: async ({ id }, fx) => void (await fx.send({ _tag: "SetKey", id }, { Operator: "the relay" })),
        },
      ],
    });
    const relayedOutcome = await runStory(relayed, {}, [
      { _tag: "Provide", key: "Operator", value: "sam" },
      { _tag: "When", command: { _tag: "Ask", id: "l-1" } },
      { _tag: "Then", aggregate: "Lock", id: "l-1", events: [{ _tag: "Asked" }, { _tag: "KeySet", by: "the relay" }] },
    ]);
    assert.deepEqual(relayedOutcome, { ok: true });
  });

  // --- Failures of the binding itself.

  await check("a policy that throws fails the story with its defect", async () => {
    const model = defineModel({
      ...counters,
      policies: [
        {
          name: "Boom",
          from: "Counter",
          react: async () => {
            throw new Error("boom");
          },
        },
      ],
    });
    const { failure } = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 1 } },
    ]);
    console.log(failure.reason);
    assert.equal(failure.reason, "a policy or projection failed: policy Boom ← Incremented (Counter/c-1#1) died: Error: boom");
  });

  await check("a decide or a keyOf that throws rejects the run with the error", async () => {
    const model = defineModel({
      ...counters,
      aggregates: [{ ...counters.aggregates[0], decide: () => { throw new Error("no"); } }],
    });
    await assert.rejects(
      runStory(model, {}, [{ _tag: "When", command: { _tag: "Increment", id: "c-1", by: 1 } }]),
      (error) => error.code === "CALLBACK" && error.message === "Counter.decide(Increment) threw: Error: no",
    );
    const keyless = defineModel({
      ...counters,
      aggregates: [{ ...counters.aggregates[0], keyOf: () => { throw new Error("no key"); } }],
    });
    await assert.rejects(
      runStory(keyless, {}, [{ _tag: "When", command: { _tag: "Increment", id: "c-1", by: 1 } }]),
      (error) => error.code === "CALLBACK" && error.message === "Counter.keyOf(Increment) threw: Error: no key",
    );
    // A command nothing decides fails its step; one without a string _tag is not a command.
    const { failure } = await story({ _tag: "When", command: { _tag: "Nope", id: "c-1" } });
    assert.equal(failure.reason, "When: nothing in the model Counters decides Nope: list it in its aggregate's commands, or host the decision of it");
    await assert.rejects(
      story({ _tag: "When", command: { id: "c-1" } }),
      (error) => error.code === "INVALID" && error.message === 'step 1 (When): a command must be an object with a string _tag, not {"id":"c-1"}',
    );
  });

  await check("unported features say so", async () => {
    await assert.rejects(
      story({ _tag: "Probe" }),
      (error) => error.code === "NOT_PORTED" && error.message === "step 1 (Probe): not ported: Story.probe",
    );
    assert.throws(
      () => defineModel({ ...counters, apis: [{}] }),
      (error) => error.code === "NOT_PORTED" && /Apis/.test(error.message),
    );
  });

  await check("what upstream refuses in a definition fails with upstream's text", async () => {
    const [counter] = counters.aggregates;
    // A decide with no function for a command is upstream's UnhandledCommand when the command is sent.
    const { Remind, ...deciding } = counter.decide;
    await assert.rejects(
      runStory(defineModel({ ...counters, aggregates: [{ ...counter, decide: deciding }] }), { stub: ["Approval"] }, [
        { _tag: "When", command: { _tag: "Remind", id: "c-1" } },
      ]),
      (error) => error.code === "INVALID" && error.message === "DefinitionError: Counter does not handle 'Remind'",
    );
    const [totals] = counters.views;
    const routed = { ...totals, keyOf: { Incremented: { mine: (event) => event.id } }, evolve: { Incremented: { theirs: (state) => state } } };
    assert.throws(
      () => defineModel({ ...counters, views: [routed] }),
      (error) => error.code === "INVALID" && error.message === "Totals.evolve.Incremented.theirs has no matching route in keyOf.Incremented",
    );
    // A policy's on names an event its source never emits (upstream's NoEmitter).
    const [policy] = counters.policies;
    assert.throws(
      () => defineModel({ ...counters, aggregates: [{ ...counter, events: ["Incremented", "Capped", "Reminded"] }], policies: [{ ...policy, on: ["Incremented", "Doubled"] }] }),
      (error) => error.code === "INVALID" && error.message.endsWith("Policy CapWhenLarge: none of Counter emits 'Doubled'"),
    );
  });
};
