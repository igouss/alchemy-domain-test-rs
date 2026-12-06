// Decisions: commands decided across the instances they read.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";

export const run = async () => {
  await check("a decide sees the id its command was sent under; sent again under it, a command answers its first receipt", async () => {
    const echoed = [];
    const counters = defineModel({
      name: "CommandIds",
      aggregates: [
        {
          name: "Counter",
          initial: { total: 0 },
          commands: ["Add"],
          keyOf: (command) => command.id,
          decide: { Add: (_, command, cx) => [{ _tag: "Added", by: command.by, commandId: cx.commandId, version: cx.version }] },
          evolve: { Added: (s, e) => ({ total: s.total + e.by }) },
        },
      ],
      decisions: [
        {
          name: "Pair",
          reads: { left: "Counter", right: "Counter" },
          keyOf: (command) => ({ left: command.left, right: command.right }),
          decide: ({ left, right }, _, cx) => [
            { stream: left.stream, event: { _tag: "Added", by: 1, commandId: cx.commandId } },
            { stream: right.stream, event: { _tag: "Added", by: 1, commandId: cx.commandId } },
          ],
        },
      ],
      policies: [
        {
          name: "Echo",
          from: "Counter",
          on: ["Added"],
          react: async ({ id, event }, fx) => {
            if (id !== "c-1") return;
            echoed.push(await fx.send({ _tag: "Add", id: "c-2", by: event.by * 10 }, {}, { commandId: "echo" }));
          },
        },
      ],
    });
    const c = (id) => ({ aggregate: "Counter", id });
    const added = (by, commandId, version) => ({ _tag: "Added", by, commandId, version });
    const { failure } = await runStory(counters, {}, [
      { _tag: "When", command: { _tag: "Add", id: "c-3", by: 1 } },
      { _tag: "Then", ...c("c-3"), events: [added(1, "story:1", 0)] },
      { _tag: "When", command: { _tag: "Add", id: "c-3", by: 2 }, commandId: "mine" },
      { _tag: "Then", ...c("c-3"), events: [added(2, "mine", 1)] },
      // Sent again under its id: its first receipt, and nothing runs again.
      { _tag: "When", command: { _tag: "Add", id: "c-3", by: 2 }, commandId: "mine" },
      { _tag: "Replied", reply: undefined },
      { _tag: "Then", ...c("c-3"), events: [] },
      // Another command under it: not applied, rejected as upstream's CommandIdReused.
      { _tag: "When", command: { _tag: "Add", id: "c-3", by: 5 }, commandId: "mine" },
      { _tag: "Rejected", rejection: { _tag: "CommandIdReused", commandId: "mine" } },
      { _tag: "Then", ...c("c-3"), events: [] },
      // A decision sees its command's id too.
      { _tag: "When", command: { _tag: "Pair", left: "p-1", right: "p-2" }, commandId: "pair" },
      { _tag: "Then", ...c("p-1"), events: [{ _tag: "Added", by: 1, commandId: "pair" }] },
      { _tag: "Then", ...c("p-2"), events: [{ _tag: "Added", by: 1, commandId: "pair" }] },
      // A policy sends under an id of its own: once, then its first receipt, then CommandIdReused.
      { _tag: "When", command: { _tag: "Add", id: "c-1", by: 1 } },
      { _tag: "Then", ...c("c-1"), events: [added(1, "story:14", 0)] },
      { _tag: "Then", ...c("c-2"), events: [added(10, "echo", 0)] },
      { _tag: "When", command: { _tag: "Add", id: "c-1", by: 1 } },
      { _tag: "Then", ...c("c-1"), events: [added(1, "story:17", 1)] },
      { _tag: "Then", ...c("c-2"), events: [] },
      { _tag: "When", command: { _tag: "Add", id: "c-1", by: 2 } },
      { _tag: "Then", ...c("c-1"), events: [added(2, "story:20", 2)] },
      { _tag: "Then", ...c("c-2"), events: [] },
    ]);
    assert.equal(failure, undefined);
    const accepted = { ok: true, value: undefined, stream: "Counter/c-2", version: 1, events: [added(10, "echo", 0)], commits: [{ stream: "Counter/c-2", version: 1 }] };
    assert.deepEqual(echoed, [accepted, accepted, { ok: false, error: { _tag: "CommandIdReused", commandId: "echo" } }]);
    // A reuse no step asserts fails the story as any rejection does.
    const unasserted = await runStory(counters, {}, [
      { _tag: "When", command: { _tag: "Add", id: "c-3", by: 1 }, commandId: "mine" },
      { _tag: "When", command: { _tag: "Add", id: "c-3", by: 5 }, commandId: "mine" },
    ]);
    assert.match(unasserted.failure.reason, /CommandIdReused/);
  });
  await check("a decision records on each instance it reads, replies, rejects, and pays several", async () => {
    const account = {
      name: "Account",
      initial: { balance: 0 },
      commands: ["Deposit"],
      keyOf: (command) => command.id,
      decide: { Deposit: (_, command) => [{ _tag: "Deposited", amount: command.amount }] },
      evolve: {
        Deposited: (s, e) => ({ balance: s.balance + e.amount }),
        Sent: (s, e) => ({ balance: s.balance - e.amount }),
        Received: (s, e) => ({ balance: s.balance + e.amount }),
      },
    };
    const bank = defineModel({
      name: "Decisions",
      aggregates: [account],
      decisions: [
        {
          name: "Transfer",
          reads: { from: "Account", to: "Account" },
          keyOf: (command) => ({ from: command.from, to: command.to }),
          decide: ({ from, to }, command, cx) =>
            command.amount > from.state.balance
              ? { _tag: "InsufficientFunds", balance: from.state.balance }
              : cx.services.stray === true
                ? [{ stream: "Account/z", event: { _tag: "Sent", amount: 1 } }]
                : [
                    { stream: from.stream, event: { _tag: "Sent", amount: command.amount, version: from.version } },
                    { stream: to.stream, event: { _tag: "Received", amount: command.amount } },
                  ],
          reply: ({ from }, events) => ({ balance: from.balance, events: events.length }),
        },
        {
          name: "PayOut",
          reads: { from: "Account", to: "Account" },
          keyOf: (command) => ({ from: command.from, to: command.to }),
          decide: ({ from, to }, command) => to.flatMap((account) => [
            { stream: from.stream, event: { _tag: "Sent", amount: command.amount } },
            { stream: account.stream, event: { _tag: "Received", amount: command.amount } },
          ]),
          reply: ({ from, to }) => ({ balance: from.balance, paid: to.map((a) => a.balance) }),
        },
      ],
    });
    const a = { aggregate: "Account", id: "a" };
    const b = { aggregate: "Account", id: "b" };
    const { failure } = await runStory(bank, {}, [
      { _tag: "Given", ...a, events: [{ _tag: "Deposited", amount: 100 }] },
      { _tag: "When", command: { _tag: "Transfer", from: "a", to: "b", amount: 30 } },
      { _tag: "Replied", reply: { balance: 70, events: 2 } },
      { _tag: "Then", ...a, events: [{ _tag: "Sent", amount: 30, version: 1 }] },
      { _tag: "Then", ...b, events: [{ _tag: "Received", amount: 30 }] },
      { _tag: "When", command: { _tag: "Transfer", from: "a", to: "b", amount: 500 } },
      { _tag: "Rejected", rejection: { _tag: "InsufficientFunds", balance: 70 } },
      { _tag: "When", command: { _tag: "PayOut", from: "a", to: ["b", "c"], amount: 10 } },
      { _tag: "Replied", reply: { balance: 50, paid: [40, 10] } },
      { _tag: "Then", ...a, events: [{ _tag: "Sent", amount: 10 }, { _tag: "Sent", amount: 10 }] },
      { _tag: "Then", ...b, events: [{ _tag: "Received", amount: 10 }] },
      { _tag: "Then", aggregate: "Account", id: "c", events: [{ _tag: "Received", amount: 10 }] },
    ]);
    assert.equal(failure, undefined);
    // An event recorded on an instance it did not read: upstream's UnreadRecord, and nothing commits.
    const stray = await runStory(bank, {}, [
      { _tag: "Given", ...a, events: [{ _tag: "Deposited", amount: 100 }] },
      { _tag: "Provide", key: "stray", value: true },
      { _tag: "When", command: { _tag: "Transfer", from: "a", to: "b", amount: 1 } },
    ]);
    assert.equal(
      stray.failure.reason,
      "When: DefinitionError: Transfer returned Sent, which is not an event recorded with a read instance's `record`",
    );
    assert.deepEqual(stray.failure.events, { "Account/a": ["Deposited"], "Account/b": [] });
    assert.throws(
      () => defineModel({ name: "Unhosted", aggregates: [account], decisions: [{ name: "X", reads: { a: "Ghost" }, keyOf: () => ({}), decide: () => [] }] }),
      /the decision X reads Ghost, which is not an aggregate of the model/,
    );
    // A policy sends a decision's command; a provided service sees the command it is made for.
    const answers = [];
    const sweeping = defineModel({
      name: "Sweeps",
      aggregates: [account],
      decisions: [
        {
          name: "Sweep",
          reads: { from: "Account", to: "Account" },
          keyOf: (command) => ({ from: command.from, to: command.to }),
          decide: ({ from, to }, command, cx) => [
            { stream: from.stream, event: { _tag: "Sent", amount: command.amount, by: cx.services.by } },
            { stream: to.stream, event: { _tag: "Received", amount: command.amount } },
          ],
          reply: ({ from }) => ({ balance: from.balance }),
        },
      ],
      policies: [
        {
          name: "SweepLarge",
          from: "Account",
          on: ["Deposited"],
          react: async ({ id, event }, fx) => {
            if (event.amount < 100) return;
            answers.push(await fx.send({ _tag: "Sweep", from: id, to: "savings", amount: event.amount }));
          },
        },
      ],
    });
    const swept = await runStory(sweeping, {}, [
      { _tag: "Provide", key: "by", make: ({ command }) => ({ ok: true, value: command._tag }) },
      { _tag: "When", command: { _tag: "Deposit", id: "a", amount: 150 } },
      // What the story provides reaches the when's command only (D5: a policy's send carries none).
      { _tag: "Then", ...a, events: [{ _tag: "Deposited", amount: 150 }, { _tag: "Sent", amount: 150 }] },
      { _tag: "Then", aggregate: "Account", id: "savings", events: [{ _tag: "Received", amount: 150 }] },
      { _tag: "When", command: { _tag: "Sweep", from: "savings", to: "a", amount: 50 } },
      { _tag: "Replied", reply: { balance: 100 } },
      { _tag: "Then", aggregate: "Account", id: "savings", events: [{ _tag: "Sent", amount: 50, by: "Sweep" }] },
      { _tag: "Then", ...a, events: [{ _tag: "Received", amount: 50 }] },
    ]);
    assert.equal(swept.failure, undefined);
    // Every instance it read, in the order of their streams' names; the first is the receipt's stream.
    assert.deepEqual(answers, [
      {
        ok: true,
        value: { balance: 0 },
        stream: "Account/a",
        version: 2,
        // Every event it committed, in the order recorded.
        events: [
          { _tag: "Sent", amount: 150 },
          { _tag: "Received", amount: 150 },
        ],
        commits: [
          { stream: "Account/a", version: 2 },
          { stream: "Account/savings", version: 1 },
        ],
      },
    ]);
  });
};
