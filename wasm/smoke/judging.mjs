// What a command declares it decides (upstream's `events` and `rejects`): the library
// judges every decision against it, and a decider that answers anything else fails what sent it.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";

export const run = async () => {
  await check("an aggregate's and a decision's undeclared answers fail what sent them", async () => {
    const counter = {
      name: "Counter",
      initial: { total: 0 },
      commands: [
        { name: "Add", events: ["Added"], rejects: ["TooBig"] },
        { name: "Shout", events: ["Added"] },
        { name: "Grumble", rejects: ["TooBig"] },
        "Free",
      ],
      keyOf: (command) => command.id,
      decide: {
        Add: (_, command) => (command.by > 10 ? { _tag: "TooBig" } : [{ _tag: "Added", by: command.by }]),
        Shout: () => [{ _tag: "Loud" }],
        Grumble: () => ({ _tag: "Sulk" }),
        Free: () => ({ _tag: "Anything" }),
      },
      evolve: (state, event) => ({ total: state.total + (event.by ?? 0) }),
    };
    const model = defineModel({
      name: "Judged",
      aggregates: [counter],
      decisions: [
        {
          name: "Move",
          reads: { from: "Counter" },
          keyOf: (command) => ({ from: command.from }),
          decide: ({ from }, command) =>
            command.by > 10 ? { _tag: "Sulk" } : [{ stream: from.stream, event: { _tag: command.loud ? "Loud" : "Added", by: command.by } }],
          events: ["Added"],
          rejects: ["TooBig"],
        },
      ],
    });
    const c = { aggregate: "Counter", id: "c-1" };
    const passed = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "Add", id: "c-1", by: 2 } },
      { _tag: "Then", ...c, events: [{ _tag: "Added", by: 2 }] },
      { _tag: "When", command: { _tag: "Add", id: "c-1", by: 20 } },
      { _tag: "Rejected", rejection: { _tag: "TooBig" } },
      // A command that declares nothing refuses with anything.
      { _tag: "When", command: { _tag: "Free", id: "c-1" } },
      { _tag: "Rejected", rejection: { _tag: "Anything" } },
      { _tag: "When", command: { _tag: "Move", from: "c-1", by: 3 } },
      { _tag: "Then", ...c, events: [{ _tag: "Added", by: 3 }] },
    ]);
    assert.equal(passed.failure, undefined);
    const reasons = [];
    for (const command of [
      { _tag: "Shout", id: "c-1" },
      { _tag: "Grumble", id: "c-1" },
      { _tag: "Move", from: "c-1", by: 1, loud: true },
      { _tag: "Move", from: "c-1", by: 11 },
    ]) {
      const { failure } = await runStory(model, {}, [{ _tag: "When", command }]);
      assert.deepEqual(failure.events, { "Counter/c-1": [] });
      reasons.push(failure.reason);
    }
    assert.deepEqual(reasons, [
      "When: DefinitionError: Counter.decide.Shout returned 'Loud', which Shout does not declare in events",
      "When: DefinitionError: Counter.decide.Grumble returned 'Sulk', which Grumble does not declare in rejects",
      "When: DefinitionError: Move.decide.Move returned 'Loud', which Move does not declare in events",
      "When: DefinitionError: Move.decide.Move returned 'Sulk', which Move does not declare in rejects",
    ]);
  });
};
