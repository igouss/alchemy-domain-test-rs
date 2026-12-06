// Projections and queries: inputs routed to keys, stores and streams written, pages and results
// answered.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";
import { counters } from "./counters.mjs";

export const run = async () => {
  await check("a projection routes inputs to keys, writes a store and appends to its stream", async () => {
    const rows = [];
    const model = defineModel({
      ...counters,
      policies: [],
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
      streams: [{ name: "Card" }],
      projections: [
        {
          name: "Ledger",
          from: ["Counter", "Move"],
          on: ["Incremented", "Moved"],
          keyOf: { Moved: { out: (event) => event.from, in: (event) => event.to } },
          project: ({ key, route, event, envelope, position }) => {
            rows.push([key, route ?? null, event._tag, envelope.stream, envelope.seq, envelope.commandId, position]);
          },
        },
        {
          name: "Cards",
          from: "Counter",
          on: ["Incremented"],
          writes: ["Card"],
          project: ({ event, position }) => [{ stream: "Card", event: { _tag: "Total", total: event.total, n: position } }],
        },
      ],
    });
    const run = (steps) => runStory(model, { stub: ["Approval"] }, steps);
    const { failure } = await run([
      { _tag: "Given", aggregate: "Counter", id: "c-1", events: [{ _tag: "Incremented", by: 1, total: 1 }] },
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 2 } },
      { _tag: "Then", aggregate: "Counter", id: "c-1", events: [{ _tag: "Incremented", by: 2, total: 3 }] },
      { _tag: "Streamed", stream: "Card", key: "c-1", events: [{ _tag: "Total", total: 1, n: 1 }, { _tag: "Total", total: 3, n: 2 }] },
      { _tag: "Streamed", stream: "Card", key: "c-1", events: [] },
      { _tag: "When", command: { _tag: "MakeMove", id: "m-1", from: "c-1", to: "c-2", amount: 5 } },
      { _tag: "Then", aggregate: "Move", id: "m-1", events: [{ _tag: "Moved", from: "c-1", to: "c-2", amount: 5 }] },
    ]);
    assert.equal(failure, undefined);
    assert.deepEqual(rows, [
      ["c-1", null, "Incremented", "Counter/c-1", 1, "given", 1],
      ["c-1", null, "Incremented", "Counter/c-1", 2, "story:2", 2],
      ["c-1", "out", "Moved", "Move/m-1", 1, "story:6", 3],
      ["c-2", "in", "Moved", "Move/m-1", 1, "story:6", 1],
    ]);
    const wrong = await run([
      { _tag: "Given", aggregate: "Counter", id: "c-1", events: [{ _tag: "Incremented", by: 1, total: 1 }] },
      { _tag: "Streamed", stream: "Card", key: "c-1", events: [{ _tag: "Total", total: 2, n: 1 }] },
    ]);
    assert.equal(
      wrong.failure.reason,
      'Streamed: on Card/c-1\n  expected [{"_tag":"Total","total":2,"n":1}]\n  actual   [{"_tag":"Total","total":1,"n":1}]',
    );
    assert.throws(
      () => defineModel({ ...counters, streams: [{ name: "Card" }], projections: [
        { name: "A", from: "Counter", writes: ["Card"], project: () => {} },
        { name: "B", from: "Counter", writes: ["Card"], project: () => {} },
      ] }),
      (error) => /Card has two writers, A and B: a stream key has exactly one/.test(error.message),
    );
  });

  await check("a query pages rows at the sizes its run's take gives, answers one result, and refuses who its handler refuses", async () => {
    // Written idempotently: every story of the model writes the same table.
    const table = new Map();
    const ledger = {
      ...counters,
      policies: [],
      build: () => ({ take: { default: 2, max: 3 } }),
      projections: [{ name: "Rows", from: "Counter", on: ["Incremented"], project: ({ key, event, envelope }) => void table.set(envelope.stream + ":" + envelope.seq, { id: envelope.stream + ":" + envelope.seq, key, by: event.by }) }],
      queries: [
        {
          name: "Movements",
          paged: true,
          take: (run) => run.take,
          handle: (input, page, cx) => {
            if (cx.services.viewer !== undefined && cx.services.viewer !== input.owner) return { ok: false, error: { _tag: "NotYours" } };
            const all = [...table.values()].filter((row) => row.key === input.id && (page.after === undefined || row.id > page.after));
            const entries = all.slice(0, page.take);
            return { ok: true, value: { entries, cursor: all.length > page.take ? entries.at(-1).id : null } };
          },
        },
        // Nothing waits here: what it waits for is checked, and changes no answer.
        { name: "Total", waitsFor: [{ projection: "Rows" }, { view: "Totals" }], handle: (input, page, cx) => ({ ok: true, value: { total: cx.states.Counter[input.id]?.total ?? 0, page: page ?? null, seen: cx.views.Totals[input.id] ?? null } }) },
      ],
    };
    const model = defineModel(ledger);
    const [movements, total] = ledger.queries;
    assert.throws(
      () => defineModel({ ...ledger, queries: [{ ...movements, paged: { default: 2, max: 3 } }] }),
      (error) => error.code === "INVALID" && error.message === "Movements.paged must be a boolean, not [object Object]",
    );
    assert.throws(
      () => defineModel({ ...ledger, queries: [{ ...total, take: () => ({ default: 1 }) }] }),
      (error) => error.code === "INVALID" && error.message === "Total.take: Total is not a paged query",
    );
    assert.throws(
      () => defineModel({ ...ledger, queries: [{ ...total, waitsFor: [{ view: "Elsewhere" }, { stream: "Card" }] }] }),
      (error) =>
        error.code === "INVALID" &&
        error.message ===
          "the model Counters is not well defined:\n  - Total waits for Elsewhere, which is not in the Domain\n  - Total waits for Card, which is not in the Domain",
    );
    assert.throws(
      () => defineModel({ ...ledger, queries: [{ ...total, waitsFor: [{ view: "Totals", stream: "Card" }] }] }),
      (error) => error.code === "INVALID" && error.message === 'Total.waitsFor[0] must be one of {projection}, {view} or {stream}, not [object Object]',
    );
    // A query is called beside the aggregates, views, streams and aggregates' commands: its name is none of theirs.
    assert.throws(
      () => defineModel({ ...ledger, queries: [{ ...total, name: "Increment", waitsFor: [] }] }),
      (error) =>
        error.code === "INVALID" &&
        error.message ===
          "the model Counters is not well defined:\n  - Two entities are named 'Increment'",
    );
    const steps = [
      { _tag: "Given", aggregate: "Counter", id: "c-1", events: [1, 2, 3, 4].map((by, i) => ({ _tag: "Incremented", by, total: [1, 3, 6, 10][i] })) },
      { _tag: "Provide", key: "viewer", value: "sam" },
      { _tag: "Query", query: "Movements", input: { id: "c-1", owner: "sam" }, rows: [{ by: 1 }, { by: 2 }] },
      { _tag: "Query", query: "Movements", input: { id: "c-1", owner: "sam" }, page: { take: Infinity }, rows: [{ by: 1 }, { by: 2 }, { by: 3 }] },
      { _tag: "Query", query: "Movements", input: { id: "c-1", owner: "sam" }, page: { after: "Counter/c-1:3", take: NaN }, check: (page) => assert.deepEqual(page.entries.map((r) => r.by), [4]) },
      { _tag: "Query", query: "Total", input: { id: "c-1" }, partial: { total: 10, page: null, seen: { total: 10 } } },
      { _tag: "Query", query: "Movements", input: { id: "c-1", owner: "kim" } },
      { _tag: "Rejected", rejection: { _tag: "NotYours" } },
    ];
    const { failure } = await runStory(model, { stub: ["Approval"] }, steps);
    assert.equal(failure, undefined);
    const unasserted = await runStory(model, { stub: ["Approval"] }, steps.slice(0, -1));
    assert.equal(unasserted.failure.reason, "the query Movements was rejected with NotYours, which no step asserts");
    const wrong = await runStory(model, { stub: ["Approval"] }, [
      ...steps.slice(0, 2),
      { _tag: "Query", query: "Movements", input: { id: "c-1", owner: "sam" }, rows: [{ by: 9 }] },
    ]);
    assert.equal(wrong.failure.reason, 'Query: Movements({ id: "c-1", owner: "sam" })\n  expected [{"by":9}]\n  actual   [{"id":"Counter/c-1:1","key":"c-1","by":1},{"id":"Counter/c-1:2","key":"c-1","by":2}]');
  });
};
