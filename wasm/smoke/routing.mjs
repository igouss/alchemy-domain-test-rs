// Keys and routes: keyed policies, views that emit and fold other views, declared events, and a
// model of many blocks.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";
import { c1, counters, Incremented } from "./counters.mjs";

export const run = async () => {
  await check("a keyed policy runs per route over two sources", async () => {
    const model = defineModel({
      ...counters,
      aggregates: [
        ...counters.aggregates,
        {
          name: "Move",
          initial: {},
          commands: ["MakeMove"],
          keyOf: (command) => command.id,
          decide: { MakeMove: (_, { from, to, amount }) => [{ _tag: "Moved", from, to, amount }] },
          evolve: { Moved: (state) => state },
        },
      ],
      policies: [
        {
          name: "Bump",
          from: ["Counter", "Move"],
          on: ["Moved", "Capped"],
          keyOf: (event, source) => (event._tag === "Moved" ? [{ key: event.from, route: "out" }, { key: event.to, route: "in" }] : source.id),
          react: async ({ key, route }, fx) => {
            if (route) await fx.send({ _tag: "Increment", id: key, by: route === "out" ? 1 : 2 });
          },
        },
      ],
    });
    const { failure } = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "MakeMove", id: "m-1", from: "c-1", to: "c-2", amount: 5 } },
      { _tag: "Then", aggregate: "Move", id: "m-1", events: [{ _tag: "Moved", from: "c-1", to: "c-2", amount: 5 }] },
      { _tag: "Then", aggregate: "Counter", id: "c-1", events: [{ _tag: "Incremented", by: 1, total: 1 }] },
      { _tag: "Then", aggregate: "Counter", id: "c-2", events: [{ _tag: "Incremented", by: 2, total: 2 }] },
    ]);
    assert.equal(failure, undefined);
  });

  await check("views emit through routes, fold other views with their state, and policies react to them", async () => {
    const moves = defineModel({
      name: "Moves",
      aggregates: [
        {
          name: "Move",
          initial: {},
          commands: ["MakeMove"],
          keyOf: (command) => command.id,
          decide: { MakeMove: (_, { from, to, amount }) => [{ _tag: "Moved", from, to, amount }] },
          evolve: { Moved: (state) => state },
        },
        {
          name: "Counter",
          initial: { capped: false },
          commands: ["Cap"],
          keyOf: (command) => command.id,
          decide: { Cap: (state) => (state.capped ? [] : [{ _tag: "Capped" }]) },
          evolve: { Capped: () => ({ capped: true }) },
        },
      ],
      views: [
        {
          // Named routes: one event, two keys, each route with its own handlers.
          name: "Flows",
          from: ["Move"],
          initial: { balance: 0 },
          keyOf: { Moved: { out: (event) => event.from, in: (event) => event.to } },
          evolve: {
            Moved: {
              out: (state, event) => ({ balance: state.balance - event.amount }),
              in: (state, event) => ({ balance: state.balance + event.amount }),
            },
          },
          events: ["Flowed"],
          emit: {
            Moved: {
              out: (event) => ({ _tag: "Flowed", direction: "out", amount: event.amount }),
              in: (event) => ({ _tag: "Flowed", direction: "in", amount: event.amount }),
            },
          },
        },
        {
          // A view over a view, reading its state.
          name: "Rich",
          from: ["Flows"],
          initial: { rich: false },
          evolve: { Flows: (_, __, { state }) => ({ rich: state.balance >= 100 }) },
        },
        {
          // Without state: it only emits.
          name: "History",
          from: ["Move"],
          events: ["Logged"],
          emit: { Moved: (event) => ({ _tag: "Logged", amount: event.amount }) },
        },
      ],
      policies: [
        {
          name: "CapWhenOverdrawn",
          from: "Flows",
          on: ["Flowed"],
          react: async ({ view, id, state }, fx) => {
            assert.equal(view, "Flows");
            if (state.balance < 0) await fx.send({ _tag: "Cap", id });
          },
        },
      ],
    });
    const outcome = await runStory(moves, {}, [
      { _tag: "When", command: { _tag: "MakeMove", id: "m-1", from: "c-1", to: "c-2", amount: 130 } },
      { _tag: "Then", aggregate: "Move", id: "m-1", events: [{ _tag: "Moved", from: "c-1", to: "c-2", amount: 130 }] },
      { _tag: "Then", aggregate: "Counter", id: "c-1", events: [{ _tag: "Capped" }] },
      { _tag: "View", view: "Flows", key: "c-1", expected: { balance: -130 } },
      { _tag: "View", view: "Flows", key: "c-2", expected: { balance: 130 } },
      { _tag: "Emitted", view: "Flows", key: "c-1", events: [{ direction: "out" }] },
      { _tag: "Emitted", view: "Flows", key: "c-2", check: (entries) => entries.length === 1 && entries[0].state.balance === 130 },
      { _tag: "View", view: "Rich", key: "c-2", expected: { rich: true } },
      { _tag: "View", view: "Rich", key: "c-1", expected: { rich: false } },
      { _tag: "Emitted", view: "History", key: "m-1", events: [{ _tag: "Logged", amount: 130 }] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    const undeclared = defineModel({
      name: "Loud",
      aggregates: [
        { name: "Counter", initial: {}, commands: ["Cap"], keyOf: (c) => c.id, decide: { Cap: () => [{ _tag: "Capped" }] }, evolve: { Capped: (s) => s } },
      ],
      views: [{ name: "Loud", from: ["Counter"], events: [], emit: { Capped: () => ({ _tag: "Capped" }) } }],
    });
    const loud = await runStory(undeclared, {}, [{ _tag: "When", command: { _tag: "Cap", id: "c-1" } }]);
    assert.equal(loud.failure.reason, "a policy or projection failed: DefinitionError: Loud emitted 'Capped', which it does not declare in events");
  });

  await check("an aggregate's events: recording another fails the story; a policy's keyOf picks by tag and routes", async () => {
    const aggregate = counters.aggregates[0];
    const declared = defineModel({ ...counters, policies: [], aggregates: [{ ...aggregate, events: ["Incremented", "Reminded"] }] });
    const capped = await runStory(declared, {}, [{ _tag: "When", command: { _tag: "Cap", id: "c-1" } }]);
    assert.equal(capped.failure.reason, "When: DefinitionError: Counter does not declare event 'Capped'");
    const keyed = defineModel({
      ...counters,
      policies: [
        {
          name: "Mirror",
          from: "Counter",
          on: ["Incremented"],
          // By tag: one key per route.
          keyOf: { Incremented: { left: (event) => `l-${event.by}`, right: (event) => `r-${event.by}` } },
          react: async ({ key, route }, fx) => {
            assert.equal(key, `${route === "left" ? "l" : "r"}-2`);
            await fx.send({ _tag: "Cap", id: key });
          },
        },
      ],
    });
    const routed = await runStory(keyed, {}, [
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 2 } },
      { _tag: "Then", ...c1, events: [Incremented(2, 2)] },
      { _tag: "Then", aggregate: "Counter", id: "l-2", events: [{ _tag: "Capped" }] },
      { _tag: "Then", aggregate: "Counter", id: "r-2", events: [{ _tag: "Capped" }] },
    ]);
    assert.deepEqual(routed, { ok: true });
  });

  await check("a policy's trigger, a keyOf and a view's evolve are given the event's envelope, with its command and its flow", async () => {
    const seen = {};
    const model = defineModel({
      ...counters,
      views: [
        {
          name: "Totals",
          from: ["Counter"],
          initial: { total: 0 },
          keyOf: { Incremented: (event, source, state, envelope) => ((seen.viewKey = envelope), source.id) },
          evolve: { Incremented: (_, event, cx) => ((seen.fold = cx.envelope), { total: event.total }) },
        },
      ],
      policies: [
        {
          name: "Note",
          from: "Counter",
          on: ["Incremented"],
          keyOf: { Incremented: (event, source, state, envelope) => ((seen.policyKey = envelope), source.id) },
          react: async ({ envelope }) => {
            seen.trigger = envelope;
          },
        },
      ],
    });
    const outcome = await runStory(model, {}, [
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 2 } },
      { _tag: "Then", ...c1, events: [Incremented(2, 2)] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    const envelope = { id: "c-1", stream: "Counter/c-1", seq: 1, at: Date.parse("2026-01-01T00:00:00Z"), commandId: "story:1", correlationId: "story:1" };
    for (const given of [seen.viewKey, seen.fold, seen.policyKey, seen.trigger]) assert.deepEqual(given, envelope);
  });

  await check("a model with forty aggregates and forty views defines and runs, each block its own", async () => {
    const many = 40;
    const counter = (i) => `Counter${i}`;
    const model = defineModel({
      name: "Many",
      aggregates: Array.from({ length: many }, (_, i) => ({
        name: counter(i),
        initial: { total: 0 },
        commands: [`Add${i}`],
        keyOf: (command) => command.id,
        decide: { [`Add${i}`]: (_, command) => [{ _tag: `Added${i}`, by: command.by }] },
        evolve: { [`Added${i}`]: (state, event) => ({ total: state.total + event.by }) },
      })),
      views: Array.from({ length: many }, (_, i) => ({
        name: `Totals${i}`,
        from: [counter(i)],
        initial: { total: 0 },
        evolve: { [`Added${i}`]: (state, event) => ({ total: state.total + event.by }) },
      })),
    });
    const last = many - 1;
    const outcome = await runStory(model, {}, [
      { _tag: "When", command: { _tag: `Add${last}`, id: "c-1", by: 3 } },
      { _tag: "Then", aggregate: counter(last), id: "c-1", events: [{ _tag: `Added${last}`, by: 3 }] },
      { _tag: "State", aggregate: counter(last), id: "c-1", expected: { total: 3 } },
      { _tag: "View", view: `Totals${last}`, key: "c-1", expected: { total: 3 } },
      { _tag: "View", view: "Totals0", key: "c-1", none: true },
    ]);
    assert.deepEqual(outcome, { ok: true });
  });
};
