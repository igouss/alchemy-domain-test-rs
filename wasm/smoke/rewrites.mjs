// Rewrites: stored events changed, views and projections rebuilt, refusals, and the invariants a
// rewrite answers to.
import assert from "node:assert/strict";
import { createHost, defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";

export const run = async () => {
  await check("a rewrite changes stored events, rebuilds views and projections, and is refused when it breaks an invariant", async () => {
    const archived = [];
    const accounts = {
      name: "Accounts",
      aggregates: [
        {
          name: "Account",
          initial: { owner: "", balance: 0 },
          commands: ["Open", "Deposit", "Erase"],
          keyOf: (command) => command.id,
          decide: {
            Open: (_, { owner }) => [{ _tag: "Opened", owner }],
            Deposit: (state, { amount }) => [{ _tag: "Deposited", amount, balance: state.balance + amount }],
            Erase: () => [{ _tag: "EraseAsked" }],
          },
          evolve: {
            Opened: (state, event) => ({ ...state, owner: event.owner }),
            Deposited: (state, event) => ({ ...state, balance: event.balance }),
            EraseAsked: (state) => state,
            BroughtForward: (_, event) => event.state,
          },
          invariants: { neverOverdrawn: (state) => state.balance >= 0 },
        },
      ],
      views: [
        {
          name: "Summary",
          from: ["Account"],
          initial: { owner: "", balance: 0 },
          evolve: {
            Opened: (state, event) => ({ ...state, owner: event.owner }),
            Deposited: (state, event) => ({ ...state, balance: event.balance }),
            BroughtForward: (_, event) => event.state,
          },
        },
      ],
      streams: [{ name: "Card" }],
      projections: [
        {
          name: "Cards",
          from: ["Account"],
          on: ["Deposited"],
          writes: ["Card"],
          project: (inputs) => inputs.map(({ event }) => [{ stream: "Card", event: { _tag: "Moved", balance: event.balance } }]),
          rewrite: (inputs) => inputs.map(({ after }) => [{ stream: "Card", events: after === undefined ? [] : [{ _tag: "Moved", balance: after.balance }] }]),
        },
      ],
      policies: [
        {
          name: "Eraser",
          from: "Account",
          on: ["EraseAsked"],
          react: async ({ id }, fx) => {
            const done = await fx.rewrite("Account", id, "ForgetOwner", { _tag: "ForgetOwner" });
            assert.equal(done.ok, true);
            assert.equal(done.value.changed, 1);
          },
        },
      ],
      rewrites: [
        {
          name: "ForgetOwner",
          aggregate: "Account",
          // It changes no event Cards consumes: Cards need not follow it.
          changes: ["Opened"],
          events: (event) => ({ ...event, owner: "" }),
        },
        {
          name: "Restate",
          aggregate: "Account",
          changes: ["Deposited"],
          events: (event, input) => ({ ...event, balance: input.balance }),
        },
      ],
      compactions: [
        {
          name: "BringForward",
          aggregate: "Account",
          rollup: (state) => [{ _tag: "BroughtForward", state }],
          archive: (batch) => void archived.push(batch.events.map((e) => e.envelope.seq)),
        },
      ],
    };
    const model = defineModel(accounts);
    const outcome = await runStory(model, {}, [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Opened", owner: "sam" }, { _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Restate", input: { _tag: "Restate", balance: 7 } },
      { _tag: "State", aggregate: "Account", id: "a-1", expected: { owner: "sam", balance: 7 } },
      { _tag: "View", view: "Summary", key: "a-1", expected: { owner: "sam", balance: 7 } },
      { _tag: "Streamed", stream: "Card", key: "a-1", events: [{ _tag: "Moved", balance: 7 }] },
      { _tag: "When", command: { _tag: "Erase", id: "a-1" } },
      { _tag: "Then", aggregate: "Account", id: "a-1", events: [{ _tag: "EraseAsked" }] },
      { _tag: "View", view: "Summary", key: "a-1", expected: { owner: "", balance: 7 } },
      { _tag: "Compact", aggregate: "Account", id: "a-1", compaction: "BringForward" },
      { _tag: "Then", aggregate: "Account", id: "a-1", events: [{ _tag: "BroughtForward", state: { owner: "", balance: 7 } }] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    assert.deepEqual(archived, [[1, 2, 3]]);
    const refused = await runStory(model, {}, [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Restate", input: { _tag: "Restate", balance: -1 } },
    ]);
    assert.equal(refused.failure.reason, "Rewrite: Restate would leave Account/a-1 breaking its invariant 'neverOverdrawn'");
    // A handler that returns nothing dies (upstream's InvalidRewrite): keeping an event is returning it.
    const blank = defineModel({ ...accounts, rewrites: [...accounts.rewrites, { name: "Blank", aggregate: "Account", events: () => undefined }] });
    const invalid = await runStory(blank, {}, [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Blank", input: { _tag: "Blank" } },
    ]);
    assert.equal(
      invalid.failure.reason,
      "Rewrite: DefinitionError: Blank returned nothing for Deposited: return the event to keep it, another event to replace it, or null to remove it",
    );
    // Whether a projection follows a rewrite is what each run's `followsRewrites` says: here the first run's does.
    let runs = 0;
    const someRuns = defineModel({
      ...accounts,
      build: () => ({ follows: ++runs === 1 }),
      projections: accounts.projections.map((projection) => ({ ...projection, followsRewrites: (run) => run.follows })),
    });
    const restate = [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Opened", owner: "sam" }, { _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Restate", input: { _tag: "Restate", balance: 7 } },
      { _tag: "Streamed", stream: "Card", key: "a-1", events: [{ _tag: "Moved", balance: 7 }] },
    ];
    assert.deepEqual(await runStory(someRuns, {}, restate), { ok: true });
    // The second run's handlers refuse the model as they are built.
    await assert.rejects(
      runStory(someRuns, {}, restate),
      (error) =>
        error.code === "INVALID" &&
        error.message ===
          "the model Accounts is not well defined:\n  - Restate changes events Cards is given, and Cards has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)",
    );
    // A host builds its handlers once: without a rewrite handler, it is refused.
    const unfollowing = defineModel({ ...accounts, projections: accounts.projections.map(({ rewrite, ...projection }) => projection) });
    assert.throws(
      () => createHost(unfollowing, {}),
      (error) => error.code === "INVALID" && error.message.endsWith("Cards has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"),
    );
    assert.throws(
      () => defineModel({ ...accounts, projections: accounts.projections.map(({ rewrite, ...projection }) => ({ ...projection, followsRewrites: () => true })) }),
      (error) => error.code === "INVALID" && error.message === "Cards.followsRewrites: Cards has no rewrite handler",
    );
    // Either handler appends ({stream, event}) or replaces what was appended for its input
    // ({stream, events}), in the order it answers: upstream's Stream.append and Stream.rewrite.
    const moved = (balance, note) => ({ _tag: "Moved", balance, ...(note === undefined ? {} : { note }) });
    const bothWays = defineModel({
      ...accounts,
      projections: accounts.projections.map((projection) => ({
        ...projection,
        project: (inputs) => inputs.map(({ event }) => [
          { stream: "Card", event: moved(event.balance, "draft") },
          { stream: "Card", events: [moved(event.balance)] },
        ]),
        rewrite: (inputs) => inputs.map(({ after }) => [
          { stream: "Card", events: [moved(after.balance)] },
          { stream: "Card", event: moved(after.balance, "restated") },
        ]),
      })),
    });
    const written = await runStory(bothWays, {}, [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Opened", owner: "sam" }, { _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "Streamed", stream: "Card", key: "a-1", events: [moved(5)] },
      { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Restate", input: { _tag: "Restate", balance: 7 } },
      { _tag: "Streamed", stream: "Card", key: "a-1", events: [moved(7, "restated")] },
    ]);
    assert.deepEqual(written, { ok: true });
    // What a rewrite hands a projection, as upstream's in-memory platform takes it (a probe of
    // upstream's runner gave these): a changed input is a new row of its key's log, one input per
    // route it had or has, sharing the row's position; an event newly given to a key is an
    // ordinary input there.
    const handed = [];
    const routed = defineModel({
      ...accounts,
      projections: [
        {
          name: "Routed",
          from: ["Account"],
          on: ["Deposited"],
          keyOf: { Deposited: { src: (event) => event.from, dst: (event) => event.to } },
          project: (inputs) => {
            for (const { key, route, position } of inputs) handed.push(`project ${key}/${route} @${position}`);
          },
          rewrite: (inputs) => {
            for (const { key, route, position, before, after } of inputs) {
              handed.push(`rewrite ${key}/${route} @${position} ${before ? "had" : "-"}/${after ? "has" : "-"}`);
            }
          },
        },
      ],
      rewrites: [
        ...accounts.rewrites,
        { name: "Move", aggregate: "Account", changes: ["Deposited"], events: (event) => ({ ...event, to: "b-1" }) },
        { name: "Swap", aggregate: "Account", changes: ["Deposited"], events: (event) => ({ ...event, from: event.to, to: event.from }) },
      ],
    });
    const given = { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Deposited", amount: 3, balance: 3, from: "a-1", to: "a-1" }] };
    assert.deepEqual(await runStory(routed, {}, [given, { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Move", input: { _tag: "Move" } }]), { ok: true });
    assert.deepEqual(handed.splice(0).sort(), ["project a-1/dst @1", "project a-1/src @1", "project b-1/dst @1", "rewrite a-1/dst @2 had/-", "rewrite a-1/src @2 had/has"]);
    const apart = { ...given, events: [{ _tag: "Deposited", amount: 3, balance: 3, from: "a-1", to: "b-1" }] };
    assert.deepEqual(await runStory(routed, {}, [apart, { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Swap", input: { _tag: "Swap" } }]), { ok: true });
    assert.deepEqual(handed.splice(0).sort(), ["project a-1/src @1", "project b-1/dst @1", "rewrite a-1/dst @2 -/has", "rewrite a-1/src @2 had/-", "rewrite b-1/dst @2 had/-", "rewrite b-1/src @2 -/has"]);
  });

  await check("fx.rewrite under a rewriteId runs once: the id again answers the first receipt, another id changes nothing more", async () => {
    const receipts = [];
    const once = defineModel({
      name: "Once",
      aggregates: [
        {
          name: "Account",
          initial: { balance: 0 },
          commands: ["Deposit", "Restate"],
          keyOf: (command) => command.id,
          decide: {
            Deposit: (state, { amount }) => [{ _tag: "Deposited", amount, balance: state.balance + amount }],
            Restate: () => [{ _tag: "RestateAsked" }],
          },
          evolve: {
            Deposited: (state, event) => ({ ...state, balance: event.balance }),
            RestateAsked: (state) => state,
          },
        },
      ],
      policies: [
        {
          name: "Restater",
          from: "Account",
          on: ["RestateAsked"],
          react: async ({ id }, fx) => {
            const restate = (balance, rewriteId) => fx.rewrite("Account", id, "Restate", { _tag: "Restate", balance }, { rewriteId });
            receipts.push(await restate(9, "restate-1"), await restate(4, "restate-1"), await restate(9, "restate-2"));
          },
        },
      ],
      rewrites: [{ name: "Restate", aggregate: "Account", changes: ["Deposited"], events: (event, input) => ({ ...event, balance: input.balance }) }],
    });
    const outcome = await runStory(once, {}, [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "When", command: { _tag: "Restate", id: "a-1" } },
      { _tag: "Then", aggregate: "Account", id: "a-1", events: [{ _tag: "RestateAsked" }] },
      { _tag: "State", aggregate: "Account", id: "a-1", expected: { balance: 9 } },
    ]);
    assert.deepEqual(outcome, { ok: true });
    const receipt = (rewriteId, changed) => ({ ok: true, value: { stream: "Account/a-1", aggregate: "Account", id: "a-1", rewriteId, changed } });
    // The second run under restate-1 asks for 4: it does not run, so the balance stays 9.
    assert.deepEqual(receipts, [receipt("restate-1", 1), receipt("restate-1", 1), receipt("restate-2", 0)]);
  });

  await check("a story calls an aggregate's invariants only for a rewrite, whose replacements must be events the aggregate declares", async () => {
    const ruled = defineModel({
      name: "Ruled",
      aggregates: [
        {
          name: "Account",
          initial: { balance: 0 },
          commands: ["Deposit"],
          events: ["Deposited"],
          keyOf: (command) => command.id,
          decide: { Deposit: (state, { amount }) => [{ _tag: "Deposited", amount, balance: state.balance + amount }] },
          evolve: { Deposited: (state, event) => ({ ...state, balance: event.balance }) },
          invariants: {
            throws: () => {
              throw new Error("invariant threw");
            },
          },
        },
      ],
      rewrites: [{ name: "Shout", aggregate: "Account", events: (event) => ({ _tag: "Shouted", amount: event.amount }) }],
    });
    const ran = await runStory(ruled, {}, [
      { _tag: "When", command: { _tag: "Deposit", id: "a-1", amount: 5 } },
      { _tag: "Then", aggregate: "Account", id: "a-1", events: [{ _tag: "Deposited", amount: 5, balance: 5 }] },
    ]);
    assert.deepEqual(ran, { ok: true });
    const shouted = await runStory(ruled, {}, [
      { _tag: "Given", aggregate: "Account", id: "a-1", events: [{ _tag: "Deposited", amount: 5, balance: 5 }] },
      { _tag: "Rewrite", aggregate: "Account", id: "a-1", rewrite: "Shout", input: { _tag: "Shout" } },
    ]);
    assert.equal(shouted.failure.reason, "Rewrite: DefinitionError: Account does not declare event 'Shouted'");
  });
};
