// Concurrent work: two policies racing on one stream run in every order, each run builds its own
// handlers, and stories that run at once keep apart.
import assert from "node:assert/strict";
import { anyOrder, defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check, sleep } from "./harness.mjs";

// --- Two policies racing on one stream.

const racing = (delay, second) => ({
  name: "Race",
  aggregates: [
    {
      name: "Subject",
      initial: 0,
      commands: ["Request"],
      keyOf: (command) => command.subjectId,
      decide: { Request: () => [{ _tag: "Requested" }] },
      evolve: { Requested: (state) => state + 1 },
    },
    {
      name: "Registry",
      initial: [],
      commands: ["Record", "Admit", "Count"],
      keyOf: (command) => command.registryId,
      decide: {
        Record: () => [{ _tag: "Recorded" }],
        Admit: () => [{ _tag: "Admitted" }],
        Count: (state) => [{ _tag: "Counted", seen: state.length }],
      },
      evolve: (state, event) => [...state, event._tag],
    },
  ],
  policies: [
    {
      name: "Records",
      from: "Subject",
      react: async (_, fx) => {
        // A slow handler: the runtime waits for it to reach its effects, and
        // nothing else runs in the middle of its turn.
        if (delay) await sleep(delay);
        await fx.send({ _tag: "Record", registryId: "shared" });
        if (delay) await sleep(delay);
        await fx.state("Registry", "shared");
      },
    },
    {
      name: second,
      from: "Subject",
      react: async (_, fx) => {
        await fx.send({ _tag: second === "Counts" ? "Count" : "Admit", registryId: "shared" });
      },
    },
  ],
});

const raceStory = async (model, expected) => {
  const seen = [];
  const outcome = await runStory(model, {}, [
    { _tag: "When", command: { _tag: "Request", subjectId: "s" } },
    { _tag: "Then", aggregate: "Subject", id: "s", events: [{ _tag: "Requested" }] },
    { _tag: "State", aggregate: "Registry", id: "shared", check: (state) => seen.push(state.join(" → ")) },
    { _tag: "Then", aggregate: "Registry", id: "shared", events: [anyOrder(expected)] },
  ]);
  return { outcome, seen };
};

export const run = async () => {
  await check("two policies writing one stream run in both orders", async () => {
    for (const delay of [0, 5]) {
      const { outcome, seen } = await raceStory(defineModel(racing(delay, "Admits")), [
        { _tag: "Recorded" },
        { _tag: "Admitted" },
      ]);
      console.log(`delay ${delay}ms: orders run: ${JSON.stringify(seen)}`);
      assert.deepEqual(outcome, { ok: true });
      assert.deepEqual(seen, ["Recorded → Admitted", "Admitted → Recorded"]);
    }
  });

  await check("an outcome that depends on the order fails in the order that changes it", async () => {
    for (const delay of [0, 5]) {
      const { outcome } = await raceStory(defineModel(racing(delay, "Counts")), [
        { _tag: "Recorded" },
        // As the policies were queued, Records runs first and Count sees one event.
        { _tag: "Counted", seen: 1 },
      ]);
      assert.equal(outcome.ok, false);
      console.log(outcome.failure.message);
      assert.ok(outcome.failure.reason.includes("in another order of concurrent work: "));
      assert.ok(outcome.failure.message.includes("Counted { seen: 0 }"), outcome.failure.message);
      assert.equal(outcome.failure.order.length, 1);
    }
  });

  await check("each run builds its handlers with build, and gives them to release when it ends", async () => {
    const race = racing(0, "Admits");
    let built = 0;
    const released = [];
    const model = defineModel({
      ...race,
      build: () => ({ run: ++built, reacted: [] }),
      release: (run) => released.push(run),
      policies: race.policies.map((policy) => ({
        ...policy,
        react: async (trigger, fx, run) => {
          run.reacted.push(policy.name);
          await policy.react(trigger, fx, run);
        },
      })),
    });
    assert.equal(built, 0, "defining the model builds no run");
    const outcome = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "Request", subjectId: "s" } },
      { _tag: "Then", aggregate: "Subject", id: "s", events: [{ _tag: "Requested" }] },
      { _tag: "Then", aggregate: "Registry", id: "shared", events: [anyOrder([{ _tag: "Recorded" }, { _tag: "Admitted" }])] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    // Two orders, two runs: each policy reacted once in each, with its own run's value.
    assert.equal(built, 2);
    assert.deepEqual(released.map((run) => run.run), [1, 2]);
    assert.deepEqual(released.map((run) => [...run.reacted].sort()), [["Admits", "Records"], ["Admits", "Records"]]);
    await assert.rejects(
      runStory(defineModel({ ...race, build: () => { throw new Error("no layer"); } }), {}, [
        { _tag: "When", command: { _tag: "Request", subjectId: "s" } },
      ]),
      (error) => error.code === "CALLBACK" && error.message.includes("build threw") && error.cause.message === "no layer",
    );
    assert.throws(() => defineModel({ ...race, release: () => {} }), (error) => error.code === "INVALID");
    // A run that ends with a saga still waiting is released too.
    const waiting = defineModel({
      name: "Waiting",
      aggregates: [],
      sagas: [{ name: "Waits", run: async (key, input, fx) => ({ ok: true, value: await fx.wait("Never") }) }],
      build: () => ({ run: ++built }),
      release: (run) => released.push(run),
    });
    built = 0;
    released.length = 0;
    const parked = await runStory(waiting, {}, [
      { _tag: "Start", saga: "Waits", key: "w-1", input: {} },
      { _tag: "Saga", saga: "Waits", key: "w-1", expected: { _tag: "Running" } },
    ]);
    assert.deepEqual(parked, { ok: true });
    assert.equal(built, 1);
    assert.deepEqual(released.map((run) => run.run), [1]);
  });

  await check("stories that run at the same time do not disturb each other", async () => {
    const alone = async (model, expected) => {
      const { outcome, seen } = await raceStory(model, expected);
      return { ok: outcome.ok, order: outcome.failure?.order ?? [], reason: outcome.failure?.reason, seen };
    };
    const admits = [{ _tag: "Recorded" }, { _tag: "Admitted" }];
    const counts = [{ _tag: "Recorded" }, { _tag: "Counted", seen: 1 }];
    const one = defineModel(racing(5, "Admits"));
    const other = defineModel(racing(5, "Admits"));
    const counting = defineModel(racing(5, "Counts"));
    const expected = [await alone(one, admits), await alone(other, admits), await alone(counting, counts)];
    const together = await Promise.all([alone(one, admits), alone(other, admits), alone(counting, counts), alone(one, admits)]);
    assert.deepEqual(together, [...expected, expected[0]]);
    assert.equal(together[2].ok, false);
    assert.equal(together[2].order.length, 1);
  });
};
