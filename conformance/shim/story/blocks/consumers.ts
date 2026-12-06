/** The blocks events feed, for the binding: views, policies and projections. */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
// Pure helpers of upstream's kernel: how an effect is run at once, and the id a ref names.
import { runInstantly, targetId } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
import type { Built } from "../layer.ts";
import { notPorted } from "../notPorted.ts";
import type { Session } from "../session.ts";
import { codecOf, decodeEnvelope, encodeInstance, type EnvelopeJson } from "../values.ts";

export const consumers = (session: Session) => {
  const { model, time, inputSinks, runEffect, decodeEvent, telemetry } = session;
  // What a handler of a view or a policy is told about where an event came
  // from: the binding names it {aggregate, id} or {view, id}.
  const refOfKey = (key: any, id: string) => (typeof key?.ref === "function" ? key.ref(id) : id);
  const sourceRef = (src: any) =>
    src.aggregate !== undefined ? model.aggByName.get(src.aggregate).ref(src.id) : refOfKey(model.viewByName.get(src.view).definition.key, src.id);
  const sourceName = (src: any) => src.aggregate ?? src.view;
  // A view's state travels with its events; an aggregate's does not.
  const sourceState = (src: any, json: unknown) => {
    if (src.view === undefined) return undefined;
    const state = model.viewByName.get(src.view).definition.state;
    return json === null || json === undefined || !state ? json : codecOf(state).decode(json);
  };
  /** Upstream's handler map (a function, or by tag or source, then by route), with each function wrapped. */
  const wrapHandlers = (handlers: any, wrap: (f: any) => any): any =>
    handlers === undefined
      ? undefined
      : typeof handlers === "function"
        ? wrap(handlers)
        : Object.fromEntries(
            Object.entries(handlers).map(([name, h]: [string, any]) => [
              name,
              h === undefined ? undefined : typeof h === "function" ? wrap(h) : Object.fromEntries(Object.entries(h).map(([route, f]: [string, any]) => [route, f && wrap(f)])),
            ]),
          );
  // One of upstream's keyOf functions, as the binding calls it: the key it names, if any.
  const keyedBy =
    (f: any) =>
    (json: any, src: any, stateJson: any, envelope: EnvelopeJson): string | undefined => {
      const key = f({ event: decodeEvent(json), source: sourceRef(src), state: sourceState(src, stateJson), envelope: decodeEnvelope(envelope) });
      return key === undefined ? undefined : targetId(key);
    };
  const viewDefs = model.views.map((view: any) => {
    const def = view.definition;
    const stateful = def.state !== undefined;
    const decodeViewState = (json: unknown) => (json === null || json === undefined ? def.initial : codecOf(def.state).decode(json));
    const contextOf = (ctx: any) => {
      const envelope = decodeEnvelope(ctx.envelope);
      return {
        key: refOfKey(def.key, ctx.key),
        source: sourceRef(ctx.source),
        state: sourceState(ctx.source, ctx.state),
        envelope,
        at: envelope.at,
      };
    };
    return {
      name: view.viewName,
      from: def.from.map((s: any) => (s.kind === "View" ? s.viewName : s.aggregateName)),
      ...(stateful ? { initial: codecOf(def.state).encode(def.initial) } : {}),
      ...(def.events ? { events: def.events.map((e: any) => e.tag) } : {}),
      keyOf: wrapHandlers(def.keyOf, keyedBy),
      evolve: wrapHandlers(def.evolve, (f) => (stateJson: any, json: any, ctx: any) => {
        const next = f(decodeViewState(stateJson), decodeEvent(json), contextOf(ctx));
        return next === null || next === undefined ? null : codecOf(def.state).encode(next);
      }),
      emit: wrapHandlers(def.emit, (f) => (json: any, ctx: any) => {
        const before = stateful ? decodeViewState(ctx.before) : null;
        const after = stateful && ctx.after !== null ? codecOf(def.state).decode(ctx.after) : null;
        const out = [f(decodeEvent(json), { ...contextOf(ctx), before, after })].flat();
        return out.map((e: any) => (e === undefined ? undefined : encodeInstance(e)));
      }),
    };
  });
  const policyDefs: Array<any> = [];
  for (const policy of model.policies) {
    {
      const def = policy.definition;
      policyDefs.push({
        name: policy.policyName,
        from: [def.from].flat().map((source: any) => (source.kind === "View" ? source.viewName : source.aggregateName)),
        on: def.on.map((e: any) => e.tag),
        // Upstream's keyRoute (Kernel.ts), as the binding runs it for views and projections:
        // by event tag, then by source name; without an entry, the source instance.
        keyOf: wrapHandlers(def.keyOf, keyedBy),
        react: async (t: any, fx: any, run: Built) => {
          const handler = Context.getOrUndefined(run.implementations, policy) as ((trigger: unknown) => Effect.Effect<void>) | undefined;
          if (handler === undefined) throw new Error("the story's layer does not implement the policy " + policy.policyName);
          time.now = Math.max(time.now, t.envelope.at);
          const ref = sourceRef(t);
          const event = decodeEvent(t.event);
          const envelope = decodeEnvelope(t.envelope);
          const state = sourceState(t, t.state);
          const key = def.key !== undefined ? refOfKey(def.key, t.key) : ref;
          // In the policy span the runtime runs the reaction in: what the handler annotates lands there.
          const exit = await runEffect(telemetry.inSpan(fx.span)(handler({ key, route: t.route ?? undefined, source: ref, event, envelope, state })), fx, run);
          // Interrupted where it waited for a saga run that was: the reaction ends interrupted.
          if (Exit.isFailure(exit) && Cause.hasInterruptsOnly(exit.cause)) return fx.interrupted();
          if (Exit.isFailure(exit)) throw Cause.squash(exit.cause);
        },
      });
    }
  }
  // Projections: the runtime hands each one input; its handler runs at once (an
  // asynchronous one is not ported) and answers what it wrote to streams (appends and rewrites).
  const projectionDefs = model.projections.map((projection: any) => {
    const def = projection.definition;
    const name = projection.projectionName;
    const implementation = (run: Built) => {
      const found = Context.getOrUndefined(run.implementations, projection) as
        | { handle: (batch: ReadonlyArray<unknown>) => Effect.Effect<void>; rewrite: ((batch: ReadonlyArray<unknown>) => Effect.Effect<void>) | undefined }
        | undefined;
      if (found === undefined) throw new Error("the story's layer does not implement the projection " + name);
      return found;
    };
    // One input to a handler, with a sink for what it writes to streams.
    const handOver = (handler: (batch: ReadonlyArray<unknown>) => Effect.Effect<void>, input: object, what: string, run: Built) => {
      const sink = { entries: [] as Array<unknown>, closed: false };
      inputSinks.set(input, sink);
      try {
        const exit = runInstantly(handler([input]).pipe(Effect.provideContext(run.context)));
        if (exit === undefined) notPorted("a projection " + what + " handler that waits on something asynchronous");
        if (Exit.isFailure(exit!)) throw Cause.squash(exit!.cause);
      } finally {
        sink.closed = true;
      }
      return sink.entries;
    };
    return {
      name,
      from: def.from.map((s: any) => (s.kind === "View" ? s.viewName : s.aggregateName)),
      on: def.on.map((e: any) => e.tag),
      writes: (def.writes ?? []).map((s: any) => s.streamName),
      keyOf: wrapHandlers(def.keyOf, keyedBy),
      project: (given: any, run: Built) => {
        const env = given.envelope;
        time.now = Math.max(time.now, env.at ?? time.now);
        const input = {
          key: refOfKey(def.key, given.key),
          route: given.route ?? undefined,
          source: sourceRef(given.source),
          event: decodeEvent(given.event),
          envelope: decodeEnvelope(env),
          state: sourceState(given.source, given.state),
          position: given.position,
        };
        return handOver(implementation(run).handle, input, "write", run);
      },
      // Whether this run's implementation has a `rewrite` handler: upstream reads it from the
      // Layer each build makes, and the binding asks once per run.
      followsRewrites: (run: Built) => (Context.getOrUndefined(run.implementations, projection) as any)?.rewrite !== undefined,
      // Upstream's Rewritten (Projection.ts): the input as it was given and as it is now.
      rewrite: (given: any, run: Built) => {
        const env = given.envelope;
        const input = {
          key: refOfKey(def.key, given.key),
          route: given.route ?? undefined,
          source: sourceRef(given.source),
          envelope: decodeEnvelope(env),
          before: given.before === undefined ? undefined : decodeEvent(given.before),
          after: given.after === undefined ? undefined : decodeEvent(given.after),
          // The source's state now, unless the event is gone (Kernel.ts projectionRewrites).
          state: given.state === null || given.state === undefined ? undefined : sourceState(given.source, given.state),
          position: given.position,
        };
        const rewrite = implementation(run).rewrite;
        if (rewrite === undefined) throw new Error("the story's layer does not implement the projection " + name + "'s rewrite");
        return handOver(rewrite, input, "rewrite", run);
      },
    };
  });
  return { viewDefs, policyDefs, projectionDefs };
};
