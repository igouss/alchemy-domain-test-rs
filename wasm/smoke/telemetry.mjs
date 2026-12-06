// Telemetry: the runtime's spans and metrics reach the functions runStory is given.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";
import { c1, Counters, counters, Incremented } from "./counters.mjs";

/** A tracer and a meter that keep what they are given; the tracer mints its own ids. */
export const recording = () => {
  const spans = new Map();
  const metrics = [];
  let next = 0;
  const tracer = {
    start: (span) => {
      next += 1;
      const context = { traceId: span.parent?.traceId ?? `trace-${next}`, spanId: `span-${next}`, sampled: true };
      spans.set(context.spanId, { ...span, ...context, attributes: { ...span.attributes }, events: [] });
      return context;
    },
    attribute: (context, key, value) => {
      spans.get(context.spanId).attributes[key] = value;
    },
    event: (context, name, at, attributes) => spans.get(context.spanId).events.push([name, at, attributes]),
    end: (context, at, exit) => {
      spans.get(context.spanId).exit = exit;
    },
  };
  const meter = { add: (...update) => metrics.push(update), record: (...update) => metrics.push(update) };
  const named = (name) => [...spans.values()].filter((span) => span.name === name);
  const one = (name) => {
    const found = named(name);
    assert.equal(found.length, 1, `one ${name}, not ${found.length}`);
    return found[0];
  };
  return { tracer, meter, spans, metrics, named, one };
};

export const run = async () => {
  await check("a story's spans and metrics reach the tracer and meter it is given: names, parents, links, correlation", async () => {
    const { tracer, meter, spans, metrics, one } = recording();
    // The span the story runs in: what its steps start continues it.
    const parentSpan = { traceId: "test-trace", spanId: "test-span", sampled: true };
    const outcome = await runStory(Counters, { stub: ["Approval"], tracer, meter, parentSpan }, [
      { _tag: "Given", ...c1, events: [Incremented(10, 10)] },
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 6 } },
      { _tag: "Then", ...c1, events: [Incremented(6, 16)] },
      { _tag: "Call", system: "Approval", operation: "check", args: { total: 16 } },
      { _tag: "Answer", system: "Approval", operation: "check", exit: { _tag: "Success", value: { ok: true } } },
      { _tag: "Then", ...c1, events: [{ _tag: "Capped" }] },
      { _tag: "Advance", by: 60 * 60 * 1000 },
      { _tag: "Then", ...c1, events: [{ _tag: "Reminded" }] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    const send = one("Domain.send Counter.Increment");
    const decide = one("Domain.decide Counter.Increment");
    assert.deepEqual(send.parent, parentSpan);
    assert.equal(send.traceId, parentSpan.traceId);
    assert.equal(send.kind, "client");
    assert.equal(decide.parent.spanId, send.spanId);
    assert.equal(decide.kind, "server");
    const flow = decide.attributes["domain.correlation_id"];
    assert.equal(flow, decide.attributes["domain.command_id"]);
    assert.equal(decide.attributes["domain.version"], 2);
    assert.deepEqual(decide.events.map(([name, , attributes]) => [name, attributes]), [["Incremented", { "domain.seq": 2 }]]);
    const policy = one("Domain.policy CapWhenLarge");
    assert.equal(policy.parent.spanId, decide.spanId);
    assert.equal(policy.traceId, decide.traceId);
    assert.equal(one("Domain.external Approval.check").parent.spanId, policy.spanId);
    const cap = one("Domain.send Counter.Cap");
    assert.equal(cap.parent.spanId, policy.spanId);
    assert.equal(cap.attributes["domain.correlation_id"], flow);
    // A scheduled command's decide starts a trace of its own, linked to the span that scheduled it.
    const schedule = one("Domain.schedule Counter.Remind");
    const remind = one("Domain.decide Counter.Remind");
    assert.equal(remind.parent, undefined);
    assert.deepEqual(remind.links.map((link) => link.context.spanId), [schedule.spanId]);
    assert.equal(remind.attributes["domain.correlation_id"], flow);
    assert.ok([...spans.values()].every((span) => span.exit?._tag === "Success"));
    assert.ok(
      metrics.some(([name, value, attributes]) => name === "domain.commands" && value === 1 &&
        JSON.stringify(attributes) === JSON.stringify({ "domain.aggregate": "Counter", "domain.command": "Increment", "domain.outcome": "accepted" })),
    );
  });

  await check("a handler is given the span it runs in, and what it sends within a span of its own continues that one", async () => {
    const { tracer, one } = recording();
    const seen = {};
    const model = defineModel({
      ...counters,
      aggregates: [{ ...counters.aggregates[0], decide: { ...counters.aggregates[0].decide, Cap: (state, command, cx) => ((seen.decide = cx.span), state.capped ? [] : [{ _tag: "Capped" }]) } }],
      policies: [{
        name: "CapInOwnSpan",
        from: "Counter",
        on: ["Incremented"],
        react: async ({ id }, fx) => {
          seen.policy = fx.span;
          await fx.within({ ...fx.span, spanId: "the-handler's-span" }).send({ _tag: "Cap", id });
        },
      }],
    });
    const outcome = await runStory(model, { stub: ["Approval"], tracer }, [
      { _tag: "When", command: { _tag: "Increment", id: "c-1", by: 1 } },
      { _tag: "Then", ...c1, events: [Incremented(1, 1)] },
      { _tag: "Then", ...c1, events: [{ _tag: "Capped" }] },
    ]);
    assert.deepEqual(outcome, { ok: true });
    const policy = one("Domain.policy CapInOwnSpan");
    assert.deepEqual(seen.policy, { traceId: policy.traceId, spanId: policy.spanId, sampled: true });
    const cap = one("Domain.send Counter.Cap");
    assert.deepEqual(cap.parent, { traceId: policy.traceId, spanId: "the-handler's-span", sampled: true });
    assert.equal(seen.decide.spanId, one("Domain.decide Counter.Cap").spanId);
  });

  await check("a saga and an adapter that observe themselves are given their cause and their caller's span, and the runtime records neither", async () => {
    const { tracer, meter, metrics, named, one } = recording();
    const seen = {};
    const model = defineModel({
      ...counters,
      sagas: [
        {
          name: "Approve",
          observesRuns: true,
          run: async (key, input, fx, run, cause) => {
            seen.cause = cause;
            seen.runSpan = fx.span;
            // The run's own span, as upstream's observeRun opens it.
            await fx.within({ traceId: "run-trace", spanId: "run-span", sampled: true }).send({ _tag: "Increment", id: key, by: 7 });
            return { ok: true, value: {} };
          },
        },
      ],
    });
    const adapters = {
      Approval: { check: { observesCalls: true, call: async (args, span) => ((seen.call = span), { ok: true, value: { ok: false } }) } },
    };
    const parentSpan = { traceId: "test-trace", spanId: "test-span", sampled: true };
    const outcome = await runStory(model, { adapters, tracer, meter, parentSpan }, [
      { _tag: "Given", ...c1, events: [Incremented(10, 10)] },
      { _tag: "Start", saga: "Approve", key: "c-1", input: {} },
      { _tag: "Then", ...c1, events: [Incremented(7, 17)] },
      { _tag: "Call", system: "Approval", operation: "check", args: { total: 17 } },
      { _tag: "Returned", system: "Approval", operation: "check", expected: { _tag: "Success", value: { ok: false } } },
      { _tag: "Saga", saga: "Approve", key: "c-1", expected: { _tag: "Completed", result: {} } },
    ]);
    assert.deepEqual(outcome, { ok: true });
    // The run was started in the story's span, in a flow named after its key; it has no span of the runtime's.
    assert.deepEqual(seen.cause, { correlationId: "c-1", trace: parentSpan });
    assert.equal(seen.runSpan, undefined);
    assert.deepEqual(named("Domain.saga Approve"), []);
    assert.deepEqual(one("Domain.send Counter.Increment").parent, { traceId: "run-trace", spanId: "run-span", sampled: true });
    // The adapter runs in the policy's span, which its own span would continue.
    const policy = one("Domain.policy CapWhenLarge");
    assert.deepEqual(seen.call, { traceId: policy.traceId, spanId: policy.spanId, sampled: true });
    assert.deepEqual(named("Domain.external Approval.check"), []);
    assert.ok(metrics.every(([name, , attributes]) => name !== "domain.external.calls" && attributes["domain.consumer"] !== "Approve"));
  });

  await check("a tracer that throws rejects the run with its error", async () => {
    const tracer = { ...recording().tracer, start: () => { throw new Error("no spans today"); } };
    await assert.rejects(
      runStory(Counters, { stub: ["Approval"], tracer }, [{ _tag: "When", command: { _tag: "Increment", id: "c-1", by: 1 } }]),
      (error) => error.code === "CALLBACK" && error.message === "the tracer's start threw: Error: no spans today",
    );
  });
};
