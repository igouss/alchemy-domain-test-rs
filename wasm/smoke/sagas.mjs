// Saga runs, their signals and deaths, and a real call through an adapter.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check, sleep } from "./harness.mjs";
import { c1, Counters, Incremented } from "./counters.mjs";

export const run = async () => {
  // --- A saga that waits for a signal.

  await check("a saga waits for a signal, then sends a command", async () => {
    const model = defineModel({
      name: "Approvals",
      aggregates: [
        {
          name: "Door",
          initial: { open: false },
          commands: ["Open"],
          keyOf: (command) => command.id,
          decide: { Open: () => [{ _tag: "Opened" }] },
          evolve: { Opened: () => ({ open: true }) },
        },
      ],
      sagas: [
        {
          name: "OpenWhenApproved",
          run: async (key, input, fx) => {
            const decision = await fx.wait("Decision");
            if (decision !== "approved") return { ok: false, error: { _tag: "Refused", decision } };
            await fx.send({ _tag: "Open", id: key });
            return { ok: true, value: { opened: key, by: input.by } };
          },
        },
      ],
    });
    const outcome = await runStory(model, {}, [
      { _tag: "Start", saga: "OpenWhenApproved", key: "d-1", input: { by: "sam" } },
      { _tag: "Saga", saga: "OpenWhenApproved", key: "d-1", expected: { _tag: "Running" } },
      { _tag: "Signal", saga: "OpenWhenApproved", key: "d-1", signal: "Decision", value: "approved" },
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Opened" }] },
      {
        _tag: "Saga",
        saga: "OpenWhenApproved",
        key: "d-1",
        expected: { _tag: "Completed", result: { opened: "d-1", by: "sam" } },
      },
    ]);
    assert.deepEqual(outcome, { ok: true });
  });

  await check("a policy reads, signals and awaits a saga run, and schedules and unschedules by id", async () => {
    let seen;
    const model = defineModel({
      name: "Runs",
      aggregates: [
        {
          name: "Door",
          initial: {},
          commands: ["Request", "Remind"],
          keyOf: (command) => command.id,
          decide: { Request: () => [{ _tag: "Requested" }], Remind: () => [{ _tag: "Reminded" }] },
          evolve: { Requested: (state) => state, Reminded: (state) => state },
        },
      ],
      sagas: [{ name: "Approve", run: async (key, input, fx) => ({ ok: true, value: await fx.wait("Decision") }) }],
      policies: [
        {
          name: "Watch",
          from: "Door",
          on: ["Requested"],
          react: async ({ id }, fx) => {
            const before = await fx.status("Approve", id);
            await fx.start("Approve", id, {});
            const running = await fx.status("Approve", id);
            await fx.signal("Approve", id, "Decision", "approved");
            const result = await fx.result("Approve", id);
            const after = await fx.status("Approve", id);
            const receipt = await fx.schedule({ _tag: "Remind", id }, { after: 1000, commandId: "remind" });
            const unknown = await fx.unschedule("Door", id, "nope");
            const cancelled = await fx.unschedule("Door", id, "remind");
            const again = await fx.unschedule("Door", id, "remind");
            seen = { before, running, result, after, receipt, unknown, cancelled, again };
          },
        },
      ],
    });
    const outcome = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "Request", id: "d-1" } },
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Requested" }] },
      { _tag: "Saga", saga: "Approve", key: "d-1", expected: { _tag: "Completed", result: "approved" } },
      { _tag: "Advance", by: 5000 },
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    assert.deepEqual(seen.before, { _tag: "NotStarted" });
    assert.deepEqual(seen.running, { _tag: "Running" });
    assert.deepEqual(seen.result, { ok: true, value: "approved" });
    assert.deepEqual(seen.after, { _tag: "Completed", result: "approved" });
    assert.equal(seen.receipt.commandId, "remind");
    assert.equal(typeof seen.receipt.at, "number");
    assert.deepEqual(seen.unknown, { ok: false, error: { _tag: "NotScheduled", aggregate: "Door", id: "d-1", commandId: "nope" } });
    assert.deepEqual(seen.cancelled, { ok: true });
    assert.deepEqual(seen.again, { ok: false, error: { _tag: "AlreadyCancelled", aggregate: "Door", id: "d-1", commandId: "remind" } });
  });

  await check("a run that dies carries its defect: a Saga step matches any defect, or the one that reads the same", async () => {
    const model = defineModel({
      name: "Dying",
      aggregates: [
        {
          name: "Door",
          initial: {},
          commands: ["Request"],
          keyOf: (command) => command.id,
          decide: { Request: () => [{ _tag: "Requested" }] },
          evolve: { Requested: (state) => state },
        },
      ],
      sagas: [
        {
          name: "Fragile",
          run: async () => {
            throw new Error("the line dropped");
          },
        },
      ],
    });
    const run = (expected) =>
      runStory(model, {}, [
        { _tag: "Start", saga: "Fragile", key: "f-1", input: {} },
        { _tag: "Saga", saga: "Fragile", key: "f-1", expected },
      ]);
    assert.deepEqual(await run({ _tag: "Died" }), { ok: true });
    assert.deepEqual(await run({ _tag: "Died", defect: "Error: the line dropped" }), { ok: true });
    assert.deepEqual(await run({ _tag: "Died", defect: new Error("the line dropped") }), { ok: true });
    const { failure } = await run({ _tag: "Died", defect: "Error: the disk filled" });
    assert.match(failure.reason, /expected .*the disk filled/);
    assert.match(failure.reason, /actual .*the line dropped/);
  });

  await check("a handler reading a dead run's status gets the value the run threw", async () => {
    const thrown = Object.assign(new Error("503 from the line"), { status: 503 });
    let seen;
    const model = defineModel({
      name: "DyingValues",
      aggregates: [
        {
          name: "Door",
          initial: {},
          commands: ["Request", "Check"],
          keyOf: (command) => command.id,
          decide: { Request: () => [{ _tag: "Requested" }], Check: () => [{ _tag: "Checked" }] },
          evolve: { Requested: (state) => state, Checked: (state) => state },
        },
      ],
      sagas: [
        {
          name: "Fragile",
          run: async () => {
            throw thrown;
          },
        },
      ],
      policies: [
        { name: "Begin", from: "Door", on: ["Requested"], react: async ({ id }, fx) => void (await fx.start("Fragile", id, {})) },
        { name: "Look", from: "Door", on: ["Checked"], react: async ({ id }, fx) => void (seen = await fx.status("Fragile", id)) },
      ],
    });
    const outcome = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "Request", id: "d-1" } },
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Requested" }] },
      { _tag: "Saga", saga: "Fragile", key: "d-1", expected: { _tag: "Died", defect: thrown } },
      { _tag: "When", command: { _tag: "Check", id: "d-1" } },
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Checked" }] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    assert.equal(seen._tag, "Died");
    assert.equal(seen.defect, thrown);
    assert.equal(seen.defect.status, 503);
  });

  await check("a run whose stubbed call the story answers Die keeps the value it was answered", async () => {
    const answered = Object.assign(new Error("socket closed"), { code: "ECONNRESET" });
    let seen;
    const model = defineModel({
      name: "DialValues",
      aggregates: [
        {
          name: "Door",
          initial: {},
          commands: ["Check"],
          keyOf: (command) => command.id,
          decide: { Check: () => [{ _tag: "Checked" }] },
          evolve: { Checked: (state) => state },
        },
      ],
      sagas: [{ name: "Dial", run: async (key, input, fx) => ({ ok: true, value: await fx.call("Line", "dial", { key }) }) }],
      policies: [{ name: "Look", from: "Door", on: ["Checked"], react: async ({ id }, fx) => void (seen = await fx.status("Dial", id)) }],
      externals: [{ system: "Line", operations: ["dial"] }],
    });
    const outcome = await runStory(model, { stub: ["Line"] }, [
      { _tag: "Start", saga: "Dial", key: "d-1", input: {} },
      { _tag: "Call", system: "Line", operation: "dial", args: { key: "d-1" } },
      { _tag: "Answer", system: "Line", operation: "dial", exit: { _tag: "Die", defect: answered } },
      { _tag: "Saga", saga: "Dial", key: "d-1", expected: { _tag: "Died", defect: "Error: socket closed" } },
      { _tag: "When", command: { _tag: "Check", id: "d-1" } },
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Checked" }] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    assert.equal(seen.defect, answered);
  });

  // --- Interrupting a run: it stops where it waits, undoes what it did, and ends interrupted.

  const doors = (run, extra = {}) =>
    defineModel({
      name: "Interrupts",
      aggregates: [
        {
          name: "Door",
          initial: {},
          commands: ["Open", "Stop", "Undo"],
          keyOf: (command) => command.id,
          decide: { Open: () => [{ _tag: "Opened" }], Stop: () => [{ _tag: "Stopped" }], Undo: () => [{ _tag: "Undone" }] },
          evolve: { Opened: (state) => state, Stopped: (state) => state, Undone: (state) => state },
        },
      ],
      sagas: [{ name: "Hold", run }],
      policies: [
        {
          name: "Steer",
          from: "Door",
          on: ["Opened", "Stopped"],
          react: async ({ id, event }, fx) => {
            if (event._tag === "Opened") await fx.start("Hold", id, {});
            else await fx.interrupt("Hold", id);
          },
        },
        ...(extra.policies ?? []),
      ],
    });
  const stopping = [
    { _tag: "When", command: { _tag: "Open", id: "d-1" } },
    { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Opened" }] },
    { _tag: "Saga", saga: "Hold", key: "d-1", expected: { _tag: "Running" } },
    { _tag: "When", command: { _tag: "Stop", id: "d-1" } },
    { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Stopped" }] },
  ];

  await check("an interrupted run stops where it waits, compensates, and ends interrupted", async () => {
    let rejected;
    const model = doors(async (key, input, fx) => {
      try {
        return { ok: true, value: await fx.wait("Go") };
      } catch (error) {
        rejected = error;
        await fx.send({ _tag: "Undo", id: key });
        return fx.interrupted();
      }
    });
    const outcome = await runStory(model, {}, [
      ...stopping,
      { _tag: "Then", aggregate: "Door", id: "d-1", events: [{ _tag: "Undone" }] },
      { _tag: "Saga", saga: "Hold", key: "d-1", expected: { _tag: "Interrupted" } },
      // A signal after it ended changes nothing.
      { _tag: "Signal", saga: "Hold", key: "d-1", signal: "Go", value: "late" },
      { _tag: "Saga", saga: "Hold", key: "d-1", expected: { _tag: "Interrupted" } },
    ]);
    assert.deepEqual(outcome, { ok: true });
    assert.equal(rejected.code, "INTERRUPTED");
  });

  await check("an interrupted run is no death: a story need not assert it, and Died does not match it", async () => {
    const model = doors(async (key, input, fx) => {
      try {
        return { ok: true, value: await fx.wait("Go") };
      } catch {
        return fx.interrupted();
      }
    });
    assert.deepEqual(await runStory(model, {}, stopping), { ok: true });
    const { failure } = await runStory(model, {}, [...stopping, { _tag: "Saga", saga: "Hold", key: "d-1", expected: { _tag: "Died" } }]);
    assert.match(failure.reason, /expected Died\n  actual   Interrupted/);
  });

  await check("a run whose compensation dies ends died", async () => {
    const model = doors(async (key, input, fx) => {
      try {
        return { ok: true, value: await fx.wait("Go") };
      } catch {
        throw new Error("the undo failed");
      }
    });
    const outcome = await runStory(model, {}, [
      ...stopping,
      { _tag: "Saga", saga: "Hold", key: "d-1", expected: { _tag: "Died", defect: "Error: the undo failed" } },
    ]);
    assert.deepEqual(outcome, { ok: true });
  });

  await check("a policy waiting for an interrupted run is interrupted with it, and fails", async () => {
    const model = doors(
      async (key, input, fx) => {
        try {
          return { ok: true, value: await fx.wait("Go") };
        } catch {
          return fx.interrupted();
        }
      },
      {
        policies: [
          {
            name: "Await",
            from: "Door",
            on: ["Opened"],
            react: async ({ id }, fx) => {
              try {
                await fx.result("Hold", id);
              } catch (error) {
                if (error.code === "INTERRUPTED") return fx.interrupted();
                throw error;
              }
            },
          },
        ],
      },
    );
    const { failure } = await runStory(model, {}, stopping);
    assert.equal(failure.reason, "a policy or projection failed: policy Await ← Opened (Door/d-1#1) was interrupted");
  });

  await check("a real call runs through its adapter, and the story asserts how it ended", async () => {
    const outcome = await runStory(
      Counters,
      {
        adapters: {
          Approval: { check: async ({ total }) => (await sleep(5), total % 2 === 0 ? { ok: true, value: { ok: true } } : { ok: false, error: { _tag: "Unavailable" } }) },
        },
      },
      [
        { _tag: "Given", ...c1, events: [Incremented(10, 10)] },
        { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 6 } },
        { _tag: "Then", ...c1, events: [Incremented(6, 16), { _tag: "Capped" }] },
        { _tag: "Call", system: "Approval", operation: "check", args: { total: 16 } },
        { _tag: "Returned", system: "Approval", operation: "check", expected: { _tag: "Success", value: { ok: true } } },
        { _tag: "Clock", at: "2026-01-01T01:00:00Z" },
        { _tag: "Then", ...c1, events: [{ _tag: "Reminded" }] },
      ],
    );
    assert.deepEqual(outcome, { ok: true });
  });
};
