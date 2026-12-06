/** The model's deciders for the binding: aggregates and decisions, on upstream's own functions. */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Schema from "effect/Schema";
// Pure helpers of upstream's kernel (how a decision is run, a rejection's tag, and the id a
// ref names). The package's exports hide "./internal", so it is imported by path:
// the same file upstream's Aggregate.js imports.
import { decidedAt, rejectionTag, runInstantly, settle, targetId } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
// How a decision's recorded event names the instance it goes to (Decision.ts, marked internal).
import { recorded, recordedOn } from "../../../node_modules/@alchemy.run/domain/lib/Decision.js";
import { notPorted } from "../notPorted.ts";
import type { Session } from "../session.ts";
import type { SpanContextJson } from "../telemetry.ts";
import { codecOf, decodeEnvelope, encodeInstance } from "../values.ts";

/** What the binding hands a decide besides its input: the clock, the caller's services and the decide span. */
type DecideCx = {
  readonly now: number;
  readonly commandId: string;
  readonly version?: number;
  readonly services: Record<string, unknown>;
  readonly span: SpanContextJson | undefined;
};

/** What a command declares it decides, by tag: the library judges each decision against it (upstream's `judge`). */
const declaration = (cls: any) => ({ events: cls.events.map((e: any) => e.tag), rejects: cls.rejects.map(rejectionTag) });

/** An event or rejection `decide` answered, encoded by its own class; a value of no Schema class as it is. */
const encodeDecided = (value: any): unknown =>
  value !== null && typeof value === "object" && Schema.isSchema(value.constructor) ? encodeInstance(value) : value;

export const deciders = (session: Session) => {
  const { model, time, lastDecided, servicesOf, decodeState, decodeEvent, telemetry } = session;
  const aggregateDefs = model.aggregates.map((aggregate: any) => {
    const def = aggregate.definition;
    const name = aggregate.aggregateName;
    const decodeCommand = (json: any) => codecOf(model.commandClass.get(json._tag)!.cls).decode(json);
    return {
      name,
      initial: codecOf(def.state).encode(def.initial),
      commands: def.commands.map((c: any) => ({ name: c.tag, ...declaration(c) })),
      // What upstream's kernel holds each commit to (UndeclaredEvent); the binding checks it.
      events: def.events.map((e: any) => e.tag),
      keyOf: (json: any) => {
        if (!def.keyOf) throw new Error(name + " has no keyOf");
        return String(def.keyOf(decodeCommand(json)));
      },
      decide: (stateJson: unknown, json: any, cx: DecideCx) => {
        time.now = cx.now;
        const command = decodeCommand(json);
        const state = decodeState(aggregate, stateJson);
        const id = def.keyOf(command);
        const now = DateTime.makeUnsafe(cx.now);
        const ctx = { id, now, stream: name + "/" + String(id), commandId: cx.commandId, version: cx.version };
        const handler = def.decide[json._tag];
        if (!handler) throw new Error("UnhandledCommand " + name + "." + json._tag);
        let decision = handler(state, command, ctx);
        if (Effect.isEffect(decision)) {
          const exit = runInstantly(telemetry.inSpan(cx.span)(decidedAt(decision, now)).pipe(Effect.provideContext(servicesOf(cx.services))));
          if (exit === undefined) notPorted("a decide that waits on something asynchronous");
          const settled = settle(exit!);
          if (settled._tag === "Failed") throw Cause.squash(settled.cause);
          decision = settled.decision;
        }
        if (!Array.isArray(decision)) return encodeDecided(decision);
        lastDecided.set(name, decision);
        return decision.map(encodeDecided);
      },
      evolve: (stateJson: unknown, json: any, env: any) => {
        const handler = def.evolve[json._tag];
        if (!handler) throw new Error(name + " has no evolve for " + json._tag);
        const event = codecOf(model.eventClass.get(json._tag)).decode(json);
        const next = handler(decodeState(aggregate, stateJson), event, decodeEnvelope(env));
        return codecOf(def.state).encode(next);
      },
      // The binding looks at them after every commit too; a story fails only on a rewrite
      // that breaks one, as upstream's kernel refuses it (Kernel.ts broken).
      invariants: Object.fromEntries(
        Object.entries(def.invariants ?? {}).map(([rule, holds]: [string, any]) => [rule, (stateJson: unknown) => holds(decodeState(aggregate, stateJson))]),
      ),
      reply: (stateJson: unknown, json: any) => {
        const cls = model.commandClass.get(json._tag)!.cls;
        const fn = def.reply?.[json._tag];
        if (!fn || !cls.reply) return undefined;
        return codecOf(cls.reply).encode(fn(decodeState(aggregate, stateJson), lastDecided.get(name) ?? []));
      },
    };
  });
  // Decisions: upstream's keyOf, decide and reply, on what the binding reads of each instance.
  // A recorded event names the instance's stream (Decision.recorded); the binding commits it there.
  const decisionDefs = model.decisions.map((decision: any) => {
    const def = decision.definition;
    const name = decision.decisionName;
    const cls = decision.command;
    const decodeCommand = (json: any) => codecOf(cls).decode(json);
    const decodeRead = (read: string, json: any) => codecOf(def.reads[read].definition.state).decode(json);
    /** Each name's value(s), as the binding hands them: one, or an array for several ids. */
    const each = (byName: Record<string, any>, f: (read: string, value: any) => unknown) =>
      Object.fromEntries(Object.entries(byName).map(([read, value]) => [read, Array.isArray(value) ? value.map((v) => f(read, v)) : f(read, value)]));
    return {
      name,
      reads: Object.fromEntries(Object.entries(def.reads).map(([read, aggregate]: [string, any]) => [read, aggregate.aggregateName])),
      ...declaration(cls),
      keyOf: (json: any) => {
        const keys = def.keyOf(decodeCommand(json));
        return Object.fromEntries(Object.entries(keys).map(([read, ids]) => [read, Array.isArray(ids) ? ids.map((id) => targetId(id)) : targetId(ids)]));
      },
      decide: (reads: Record<string, any>, json: any, cx: DecideCx) => {
        time.now = cx.now;
        const command = decodeCommand(json);
        const now = DateTime.makeUnsafe(cx.now);
        const seen = each(reads, (read, r) => ({ id: r.id, stream: r.stream, state: decodeRead(read, r.state), version: r.version, record: (event: unknown) => recorded(r.stream, event) }));
        const ctx = { now, commandId: cx.commandId };
        let decision = def.decide(seen, command, ctx);
        if (Effect.isEffect(decision)) {
          const exit = runInstantly(telemetry.inSpan(cx.span)(decidedAt(decision, now)).pipe(Effect.provideContext(servicesOf(cx.services))));
          if (exit === undefined) notPorted("a decide that waits on something asynchronous");
          const settled = settle(exit!);
          if (settled._tag === "Failed") throw Cause.squash(settled.cause);
          decision = settled.decision;
        }
        if (!Array.isArray(decision)) return encodeDecided(decision);
        // Each item names the instance it is recorded on, or none (an event not recorded with a read's `record`).
        return (decision as ReadonlyArray<any>).map((item) =>
          recordedOn(item) === undefined ? { stream: null, event: encodeDecided(item) } : { stream: recordedOn(item), event: encodeDecided(item.event) },
        );
      },
      reply: (states: Record<string, any>, events: ReadonlyArray<any>) => {
        if (!def.reply || !cls.reply) return undefined;
        return codecOf(cls.reply).encode(def.reply(each(states, decodeRead), events.map(decodeEvent)));
      },
    };
  });
  return { aggregateDefs, decisionDefs };
};
