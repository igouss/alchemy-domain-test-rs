// A host: the model run outside a story, driven by its caller through createHost.
import assert from "node:assert/strict";
import { createHost, defineModel } from "../pkg/alchemy_domain_test_wasm.js";
import { check, sleep } from "./harness.mjs";
import { counters, Counters, Incremented } from "./counters.mjs";
import { recording } from "./telemetry.mjs";

const HOUR = 60 * 60 * 1000;
const START = Date.parse("2026-01-01T00:00:00Z");

/** The policy's approval, answered after a timer, as a real call is. */
const approving = (ok) => ({ Approval: { check: async () => (await sleep(5), { ok: true, value: { ok } }) } });

/** Counters with a paged query that asks for an actor, a rewrite, and a saga that counts. */
const Ledger = defineModel({
  ...counters,
  queries: [
    {
      name: "Leaders",
      paged: true,
      take: () => ({ default: 2, max: 3 }),
      handle: (input, page, cx) => {
        if (cx.services.actor === undefined) return { ok: false, error: { _tag: "Anonymous" } };
        const rows = Object.entries(cx.views.Totals ?? {})
          .map(([key, state]) => ({ key, total: state.total }))
          .filter((row) => row.total >= input.atLeast)
          .sort((a, b) => a.key.localeCompare(b.key));
        const from = page.after === undefined ? 0 : rows.findIndex((row) => row.key === page.after) + 1;
        const entries = rows.slice(from, from + page.take);
        const more = from + page.take < rows.length;
        return { ok: true, value: { entries, cursor: more ? entries.at(-1).key : null } };
      },
    },
  ],
  rewrites: [
    {
      name: "Halve",
      aggregate: "Counter",
      changes: ["Incremented"],
      events: (event) => ({ ...event, by: event.by / 2, total: event.total / 2 }),
    },
  ],
  sagas: [
    {
      name: "Count",
      run: async (key, input, fx) => {
        await fx.send({ _tag: "Increment", id: key, by: input.by });
        return { ok: true, value: { counted: input.by } };
      },
    },
  ],
});

const increment = (id, by) => ({ _tag: "Increment", id, by });

const invalid = (message) => (error) => error.code === "INVALID" && error.message === message;

export const run = async () => {
  await check("a host: a send's receipt, a resend under its id answers it, another command under it is CommandIdReused", async () => {
    const host = createHost(Counters, { adapters: approving(false) });
    const first = host.send(increment("c-1", 3), { commandId: "i-1" });
    assert.deepEqual(first, {
      ok: true,
      value: { total: 3 },
      stream: "Counter/c-1",
      version: 1,
      events: [Incremented(3, 3)],
      commits: [{ stream: "Counter/c-1", version: 1 }],
    });
    assert.deepEqual(host.send(increment("c-1", 3), { commandId: "i-1" }), first);
    assert.deepEqual(host.send(increment("c-1", 4), { commandId: "i-1" }), {
      ok: false,
      error: { _tag: "CommandIdReused", commandId: "i-1" },
    });
    assert.deepEqual(host.send(increment("c-1", 11)), { ok: false, error: { _tag: "TooBig", max: 10 } });
    assert.deepEqual(host.events("Counter", "c-1"), [{ seq: 1, event: Incremented(3, 3) }]);
    assert.equal(host.version("Counter", "c-1"), 1);
    assert.deepEqual(host.state("Counter", "c-1"), { total: 3, capped: false });
    host.close();
    assert.throws(() => host.state("Counter", "c-1"), invalid("the host is closed"));
  });

  await check("a host's policy reacts as it settles, through its adapter, and not before", async () => {
    const host = createHost(Counters, { adapters: approving(true) });
    host.send(increment("c-1", 10));
    host.send(increment("c-1", 6));
    assert.deepEqual(host.state("Counter", "c-1"), { total: 16, capped: false });
    await host.settle();
    assert.deepEqual(host.state("Counter", "c-1"), { total: 16, capped: true });
    assert.deepEqual(host.view("Totals", "c-1"), { total: 16 });
    assert.deepEqual(host.view("Totals", "c-2"), undefined);
    assert.deepEqual(host.commits(), [1, 2, 3].map((seq) => ({ stream: "Counter/c-1", seq })));
    assert.deepEqual(host.failures(), []);
    host.close();
  });

  await check("a host's next wake is a scheduled command's time, and it fires once the clock is advanced and the host settles", async () => {
    const host = createHost(Counters, { adapters: approving(true), start: "2026-01-01T00:00:00Z" });
    host.send(increment("c-1", 10));
    host.send(increment("c-1", 6));
    await host.settle();
    // RemindWhenCapped scheduled a Remind an hour on.
    assert.equal(host.now(), START);
    assert.equal(host.nextWake(), START + HOUR);
    host.advance(HOUR - 1);
    await host.settle();
    assert.equal(host.version("Counter", "c-1"), 3);
    host.advance(1);
    await host.settle();
    assert.deepEqual(host.events("Counter", "c-1").at(-1), { seq: 4, event: { _tag: "Reminded" } });
    assert.equal(host.nextWake(), undefined);
    assert.deepEqual(host.setClock(START), { ok: false, error: { _tag: "ClockMovedBack", now: START + HOUR, at: START } });
    host.close();
  });

  await check("a host's unschedule names the instance and the id: NotScheduled, AlreadyCancelled, AlreadyExecuted", async () => {
    const host = createHost(Counters, { adapters: approving(false) });
    const named = (_tag, commandId) => ({ ok: false, error: { _tag, aggregate: "Counter", id: "c-1", commandId } });
    assert.deepEqual(host.unschedule("Counter", "c-1", "r-0"), named("NotScheduled", "r-0"));
    assert.deepEqual(host.schedule({ _tag: "Remind", id: "c-1" }, { after: 1000, commandId: "r-1" }), { commandId: "r-1", at: START + 1000 });
    assert.deepEqual(host.unschedule("Counter", "c-1", "r-1"), { ok: true });
    assert.deepEqual(host.unschedule("Counter", "c-1", "r-1"), named("AlreadyCancelled", "r-1"));
    host.schedule({ _tag: "Remind", id: "c-1" }, { at: START + 1000, commandId: "r-2" });
    host.advance(1000);
    await host.settle();
    assert.deepEqual(host.unschedule("Counter", "c-1", "r-2"), named("AlreadyExecuted", "r-2"));
    assert.throws(() => host.schedule({ _tag: "Remind", id: "c-1" }, {}), (error) => error.code === "INVALID");
    assert.throws(
      () => host.send({ _tag: "Nope", id: "c-1" }, {}),
      (error) => error.code === "DEFECT" && error.message === "nothing in the model Counters decides Nope: list it in its aggregate's commands, or host the decision of it",
    );
    host.close();
  });

  await check("a host's paged query answers a page at a time, as its caller", async () => {
    const host = createHost(Ledger, { adapters: approving(false) });
    for (const [id, by] of [["a", 1], ["b", 2], ["c", 3], ["d", 4]]) host.send(increment(id, by));
    const actor = { services: { actor: "sam" } };
    assert.deepEqual(host.query("Leaders", { atLeast: 2 }), { ok: false, error: { _tag: "Anonymous" } });
    const first = host.query("Leaders", { atLeast: 2 }, actor);
    assert.deepEqual(first, { ok: true, value: { entries: [{ key: "b", total: 2 }, { key: "c", total: 3 }], cursor: "c" } });
    assert.deepEqual(host.query("Leaders", { atLeast: 2 }, { ...actor, after: "c", take: 10 }), {
      ok: true,
      value: { entries: [{ key: "d", total: 4 }], cursor: null },
    });
    host.close();
  });

  await check("a host's rewrite under a rewriteId runs once, and rewritten reads its receipt", async () => {
    const host = createHost(Ledger, { adapters: approving(false) });
    host.send(increment("c-1", 4));
    host.send(increment("c-1", 2));
    const receipt = host.rewrite("Counter", "c-1", "Halve", { _tag: "Halve" }, { rewriteId: "halve-1" });
    const expected = { stream: "Counter/c-1", aggregate: "Counter", id: "c-1", rewriteId: "halve-1", changed: 2 };
    assert.deepEqual(receipt, { ok: true, value: expected });
    assert.deepEqual(host.rewrite("Counter", "c-1", "Halve", { _tag: "Halve" }, { rewriteId: "halve-1" }), receipt);
    assert.deepEqual(host.events("Counter", "c-1").map(({ event }) => event), [Incremented(2, 2), Incremented(1, 3)]);
    assert.deepEqual(host.view("Totals", "c-1"), { total: 3 });
    assert.deepEqual(host.rewritten(receipt.value), { ok: true });
    assert.deepEqual(host.rewritten({ ...receipt.value, rewriteId: "halve-2" }), {
      ok: false,
      error: { _tag: "NeverRan", stream: "Counter/c-1", rewriteId: "halve-2" },
    });
    host.close();
  });

  await check("a saga a host starts twice runs once, and its result is the first start's", async () => {
    const host = createHost(Ledger, { adapters: approving(false) });
    const started = host.start("Count", "c-9", { by: 2 });
    assert.deepEqual(started, { saga: "Count", key: "c-9" });
    assert.deepEqual(host.start("Count", "c-9", { by: 5 }), started);
    assert.deepEqual(host.status("Count", "c-9"), { _tag: "Running" });
    const [, result] = await Promise.all([host.settle(), host.result("Count", "c-9")]);
    assert.deepEqual(result, { ok: true, value: { counted: 2 } });
    assert.deepEqual(host.status("Count", "c-9"), { _tag: "Completed", result: { counted: 2 } });
    assert.deepEqual(host.state("Counter", "c-9"), { total: 2, capped: false });
    assert.deepEqual(host.deaths(), []);
    host.close();
  });

  await check("a host gives a saga run no services: start refuses them INVALID", async () => {
    const host = createHost(Ledger, { adapters: approving(false) });
    assert.throws(
      () => host.start("Count", "c-9", { by: 2 }, { services: { actor: "sam" } }),
      invalid("options.services: a host gives a saga run no services: its handler gives each command it sends what it needs"),
    );
    assert.deepEqual(host.status("Count", "c-9"), { _tag: "NotStarted" });
    host.close();
  });

  await check("a host interrupts a run: it ends interrupted, and its result rejects INTERRUPTED", async () => {
    const host = createHost(
      defineModel({
        name: "Holding",
        sagas: [
          {
            name: "Hold",
            run: async (key, input, fx) => {
              try {
                return { ok: true, value: await fx.wait("Go") };
              } catch {
                return fx.interrupted();
              }
            },
          },
        ],
      }),
    );
    host.start("Hold", "h-1", {});
    await host.settle();
    assert.deepEqual(host.status("Hold", "h-1"), { _tag: "Running" });
    host.interrupt("Hold", "h-1");
    const [, rejected] = await Promise.all([host.settle(), host.result("Hold", "h-1").catch((error) => error)]);
    assert.equal(rejected.code, "INTERRUPTED");
    assert.deepEqual(host.status("Hold", "h-1"), { _tag: "Interrupted" });
    assert.deepEqual(host.deaths(), []);
    host.close();
  });

  await check("a host's spans and metrics reach the tracer and meter it is given, in its span or its caller's", async () => {
    const { tracer, meter, metrics, named } = recording();
    const parentSpan = { traceId: "host-trace", spanId: "host-span", sampled: true };
    const host = createHost(Counters, { adapters: approving(true), tracer, meter, parentSpan });
    host.send(increment("c-1", 10));
    const caller = { traceId: "caller-trace", spanId: "caller-span", sampled: true };
    host.send(increment("c-2", 1), { parentSpan: caller });
    await host.settle();
    const sends = named("Domain.send Counter.Increment");
    assert.deepEqual(sends.map((span) => span.parent), [parentSpan, caller]);
    const decides = named("Domain.decide Counter.Increment");
    assert.deepEqual(decides.map((span) => span.parent.spanId), sends.map((span) => span.spanId));
    // The policy reacts to each as the host settles, in the decide's trace.
    const policies = named("Domain.policy CapWhenLarge");
    assert.deepEqual(policies.map((span) => span.parent.spanId), decides.map((span) => span.spanId));
    assert.ok(
      metrics.some(([name, value, attributes]) => name === "domain.commands" && value === 1 && attributes["domain.outcome"] === "accepted"),
    );
    assert.equal(named("Domain.view Totals").length, 2);
    host.close();
    // Upstream's `telemetry: { views: false }`: the host leaves out each view's fold.
    const quiet = recording();
    const untraced = createHost(Counters, { adapters: approving(true), tracer: quiet.tracer, telemetry: { views: false } });
    untraced.send(increment("c-1", 1));
    assert.deepEqual([quiet.named("Domain.decide Counter.Increment").length, quiet.named("Domain.view Totals").length], [1, 0]);
    untraced.close();
    assert.throws(() => createHost(Counters, { telemetry: { views: "no" } }), invalid("options.telemetry.views: true or false"));
  });

  await check("a host takes a JS number as an integer only where it is one exactly: up to the largest safe integer, and no fraction of a count, NaN, Infinity or negative duration", async () => {
    const host = createHost(Ledger, { adapters: approving(false) });
    host.send(increment("c-1", 4));
    const { value: receipt } = host.rewrite("Counter", "c-1", "Halve", { _tag: "Halve" }, { rewriteId: "halve-1" });
    assert.throws(() => host.rewritten({ ...receipt, changed: 1.5 }), invalid("the receipt's changed must be a whole number, not 1.5"));
    assert.throws(() => host.rewritten({ ...receipt, changed: 2 ** 53 }), invalid("the receipt's changed is out of range: 9007199254740992"));
    assert.throws(() => host.advance(-1), invalid("advance's duration must not be negative, not -1"));
    assert.throws(() => host.advance(NaN), invalid("advance's duration must be a finite number, not NaN"));
    assert.throws(() => host.advance(Infinity), invalid("advance's duration must be a finite number, not Infinity"));
    assert.throws(() => host.setClock(2 ** 53), invalid("setClock's time is out of range: 9007199254740992"));
    assert.deepEqual(host.setClock(Number.MAX_SAFE_INTEGER), { ok: true });
    assert.equal(host.now(), Number.MAX_SAFE_INTEGER);
    host.close();
  });

  await check("a host's clock moved past the largest safe integer is INVALID to read, not a rounded number", async () => {
    const host = createHost(Counters, {});
    host.setClock(Number.MAX_SAFE_INTEGER);
    host.advance(1);
    const past = "9007199254740992 is out of range: a JS number holds every integer only up to ±9007199254740991";
    assert.throws(() => host.now(), invalid(past));
    assert.throws(() => host.setClock(0), invalid(past));
    host.close();
  });
};
