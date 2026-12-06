/**
 * One story's run on the wasm runtime: what its parts share (the model, the story's services,
 * the clock, handles), and the helpers they all use to run effects and encode or decode values.
 */
import { capture as captureRequestContext, restore as restoreRequestContext } from "../../node_modules/@alchemy.run/domain/lib/RequestContext.js";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import { CurrentFx } from "./fx.ts";
import type { Built } from "./layer.ts";
import type { Model } from "./model.ts";
import { makeTelemetry, RegisterSpan } from "./telemetry.ts";
import { codecOf, passValue, tagOfRejection, takeValue, type Handles } from "./values.ts";
import type { Wasm } from "./wasm.ts";

/** What a query's handler reads while it runs: the model as the binding hands it over. */
type QueryReading = { views: Record<string, Record<string, unknown>>; states: Record<string, Record<string, unknown>>; open: (sealed: unknown) => any };

export const makeSession = (wasm: Wasm, domain: any, options: any, model: Model, outer: Context.Context<never>) => {
  const handles: Handles = { values: new Map(), next: 0 };
  // The services Provide steps name, by key: a story's steps fill it (steps.ts), its handlers read it.
  const provideTags = new Map<string, Context.Key<unknown, unknown>>();
  const session = {
    wasm,
    domain,
    options,
    model,
    outer,
    handles,
    time: { now: Date.parse("2026-01-01T00:00:00.000Z") },
    // External systems stubbed by options.stub, by name.
    stubbed: new Map<string, any>((options.stub ?? []).map((s: any) => [s.systemName, s])),
    // The services handlers run under: each host module adds its clients.
    hostContext: Context.empty() as Context.Context<unknown>,
    /** What a query's handler reads while it runs: the model as the binding hands it over. */
    queryReading: undefined as QueryReading | undefined,
    /** The appends of the input each projection handler is handling, by the input it was handed. */
    inputSinks: new WeakMap<object, { entries: Array<unknown>; closed: boolean }>(),
    provideTags,
    // The events each aggregate's last decide recorded, for its reply.
    lastDecided: new Map<string, ReadonlyArray<any>>(),
    // The runtime's spans and metrics, forwarded to the story fiber's tracer and upstream's metrics.
    telemetry: makeTelemetry(outer),
  };
  /** Run an effect under the story's services, or under one run's (with its workflow engine). */
  const runEffect = <A>(effect: Effect.Effect<A, unknown, unknown>, fx?: any, run?: Built) =>
    Effect.runPromiseExit(
      (fx === undefined ? effect : effect.pipe(Effect.provideService(CurrentFx, fx), Effect.provideService(RegisterSpan, session.telemetry.register))).pipe(
        Effect.provideContext(run?.context ?? Context.merge(outer, session.hostContext)),
      ),
    );
  /**
   * The request context where a command is sent or scheduled (upstream's RequestContext.capture):
   * it travels with the command to its decide. A service the story provides goes as its Provide
   * step passes it; any other, encoded, and is restored for decide.
   */
  const carried = Effect.gen(function* () {
    const captured = (yield* captureRequestContext) as Record<string, unknown>;
    const out: Record<string, unknown> = {};
    for (const [key, json] of Object.entries(captured)) {
      const tag = provideTags.get(key);
      out[key] = tag === undefined ? json : passValue(handles, Option.getOrThrow(yield* Effect.serviceOption(tag)));
    }
    return out;
  });
  const encodeCommand = (command: any) => {
    const entry = model.commandClass.get(command?._tag);
    if (!entry) throw new Error("the model has no command " + String(command?._tag));
    return codecOf(entry.cls).encode(command);
  };
  const decodeState = (aggregate: any, json: unknown) => codecOf(aggregate.definition.state).decode(json);
  const decodeRejection = (cls: any, json: any) => {
    const r = cls.rejects.find((r: any) => (r.identifier ?? r.tag ?? r._tag ?? r.ast?.annotations?.identifier) === json?._tag || tagOfRejection(r) === json?._tag);
    return r ? codecOf(r).decode(json) : json;
  };
  const decodeEvent = (json: any) => codecOf(model.eventClass.get(json._tag)).decode(json);
  const servicesOf = (services: Record<string, unknown> | undefined) => {
    let context = Context.empty() as Context.Context<unknown>;
    for (const [key, value] of Object.entries(services ?? {})) {
      const tag = provideTags.get(key);
      context =
        tag !== undefined
          ? Context.add(context, tag, takeValue(handles, value))
          : Context.merge(context, Effect.runSync(restoreRequestContext({ [key]: value })) as Context.Context<unknown>);
    }
    return context;
  };
  return Object.assign(session, { runEffect, carried, encodeCommand, decodeState, decodeRejection, decodeEvent, servicesOf });
};

export type Session = ReturnType<typeof makeSession>;
