// A counter, a view, a policy that calls a stubbed operation then sends a command, and a policy that
// schedules a command: the model most topics build on, and its first stories.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";

// --- A counter, a view, a policy that calls a stubbed operation then sends a command,
// --- and a policy that schedules a command.

export const counters = {
  name: "Counters",
  aggregates: [
    {
      name: "Counter",
      initial: { total: 0, capped: false },
      commands: ["Increment", "Cap", "Remind"],
      keyOf: (command) => command.id,
      decide: {
        Increment: (state, command) =>
          command.by > 10
            ? { _tag: "TooBig", max: 10 }
            : [{ _tag: "Incremented", by: command.by, total: state.total + command.by }],
        Cap: (state) => (state.capped ? [] : [{ _tag: "Capped" }]),
        Remind: (state) => (state.capped ? [{ _tag: "Reminded" }] : []),
      },
      evolve: {
        Incremented: (state, event) => ({ ...state, total: event.total }),
        Capped: (state) => ({ ...state, capped: true }),
        Reminded: (state) => state,
      },
      reply: { Increment: (state) => ({ total: state.total }) },
    },
  ],
  views: [
    {
      name: "Totals",
      from: ["Counter"],
      initial: { total: 0 },
      evolve: { Incremented: (_, event) => ({ total: event.total }) },
    },
  ],
  policies: [
    {
      name: "CapWhenLarge",
      from: "Counter",
      on: ["Incremented"],
      react: async ({ id, event }, fx) => {
        if (event.total < 15) return;
        const answer = await fx.call("Approval", "check", { total: event.total });
        if (answer.ok && answer.value.ok) await fx.send({ _tag: "Cap", id });
      },
    },
    {
      name: "RemindWhenCapped",
      from: "Counter",
      on: ["Capped"],
      react: async ({ id }, fx) => {
        await fx.schedule({ _tag: "Remind", id }, { after: 60 * 60 * 1000 });
      },
    },
  ],
  externals: [{ system: "Approval", operations: ["check"] }],
};
export const Counters = defineModel(counters);
export const story = (...steps) => runStory(Counters, { stub: ["Approval"] }, steps);

export const c1 = { aggregate: "Counter", id: "c-1" };
export const Incremented = (by, total) => ({ _tag: "Incremented", by, total });

export const run = async () => {
  await check("a passing story: decide, reply, view, a stubbed call, a policy's command, a scheduled command", async () => {
    const outcome = await story(
      { _tag: "Given", ...c1, events: [Incremented(10, 10)] },
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 6 } },
      { _tag: "Then", ...c1, events: [Incremented(6, 16)] },
      { _tag: "Replied", reply: { total: 16 } },
      { _tag: "Call", system: "Approval", operation: "check", args: { total: 16 } },
      { _tag: "Answer", system: "Approval", operation: "check", exit: { _tag: "Success", value: { ok: true } } },
      { _tag: "Then", ...c1, events: [{ _tag: "Capped" }] },
      { _tag: "View", view: "Totals", key: "c-1", expected: { total: 16 } },
      { _tag: "Advance", by: 60 * 60 * 1000 },
      { _tag: "Then", ...c1, events: [{ _tag: "Reminded" }] },
      { _tag: "State", ...c1, partial: { capped: true } },
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 11 } },
      { _tag: "Rejected", rejection: { _tag: "TooBig", max: 10 } },
    );
    assert.deepEqual(outcome, { ok: true });
  });

  await check("a state that differs fails with both states, as JSON", async () => {
    const outcome = await story(
      { _tag: "Given", ...c1, events: [Incremented(2, 2)] },
      { _tag: "State", ...c1, expected: { total: 3, capped: false } },
    );
    assert.equal(outcome.ok, false);
    const { failure } = outcome;
    console.log(failure.message);
    assert.ok(
      failure.message.includes('Counter/c-1\n  expected {"total":3,"capped":false}\n  actual   {"total":2,"capped":false}'),
    );
    assert.equal(failure.step, 2);
    assert.deepEqual(
      failure.steps.map((s) => [s.step, s.kind, s.status]),
      [
        [1, "Given", "passed"],
        [2, "State", "failed"],
      ],
    );
    assert.deepEqual(failure.events, { "Counter/c-1": ["Incremented"] });
    assert.deepEqual(failure.order, []);
    assert.ok(failure.message.startsWith(failure.reason));
  });

  await check("a then that differs fails, showing events as upstream does", async () => {
    const outcome = await story(
      { _tag: "Given", ...c1, events: [Incremented(2, 2)] },
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 3 } },
      { _tag: "Then", ...c1, events: [Incremented(3, 6)] },
    );
    const { failure } = outcome;
    console.log(failure.message);
    assert.ok(
      failure.reason.includes(
        'Then: on Counter/c-1\n  expected [{"_tag":"Incremented","by":3,"total":6}]\n  actual   [{"_tag":"Incremented","by":3,"total":5}]',
      ),
    );
    assert.ok(failure.message.includes("expected Incremented { by: 3, total: 6 }"), failure.message);
  });

  await check("a rejection no step asserts fails the story", async () => {
    const { failure } = await story({ _tag: "When", command: { _tag: "Increment", id: "c-1", by: 11 } });
    console.log(failure.message);
    assert.equal(failure.reason, "the command was rejected with TooBig, which no step asserts");
  });

  await check("an unanswered stubbed call fails the story at the end", async () => {
    const { failure } = await story(
      { _tag: "Given", ...c1, events: [Incremented(10, 10)] },
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 6 } },
      { _tag: "Then", ...c1, events: [Incremented(6, 16)] },
      { _tag: "Replied", reply: { total: 16 } },
    );
    console.log(failure.message);
    assert.equal(
      failure.reason,
      'unanswered external system calls at the end of the story: [Approval.check({"total":16})]',
    );
  });
};
