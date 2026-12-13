/** The blocks events feed, for the binding: views, policies and projections. */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
// Pure helpers of upstream's kernel: how an effect is run at once, and the id a ref names.
import { runInstantly, targetId } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
// Upstream's reading of a projection's batch option (Projection.ts).
import { batchMillis } from "../../../node_modules/@alchemy.run/domain/lib/Projection.js";
import { implementationOf, type Built } from "../layer.ts";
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
  // A view's state travels with its events; an aggregate's does not.
  const sourceState = (src: any, json: unknown) => {
    if (src.view === undefined) return undefined;
    const state = model.viewByName.get(src.view).definition.state;
    return json === null || json === undefined || !state ? json : codecOf(state).decode(json);
  };
  /** The names of the blocks a consumer is fed by (`from`: one, or several). */
  const sourceNames = (from: any) => [from].flat().map((source: any) => (source.kind === "View" ? source.viewName : source.aggregateName));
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
      from: sourceNames(def.from),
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
  const policyDefs = model.policies.map((policy: any) => {
    const def = policy.definition;
    return {
      name: policy.policyName,
      from: sourceNames(def.from),
      on: def.on.map((e: any) => e.tag),
      // Upstream's keyRoute (Kernel.ts), as the binding runs it for views and projections:
      // by event tag, then by source name; without an entry, the source instance.
      keyOf: wrapHandlers(def.keyOf, keyedBy),
      react: async (t: any, fx: any, run: Built) => {
        const handler = implementationOf<(trigger: unknown) => Effect.Effect<void>>(run, policy, "policy " + policy.policyName);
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
    };
  });
  // Projections: the runtime hands each one a run of a key's inputs; its handler runs at once (an
  // asynchronous one is not ported) and answers what it wrote to streams for each input.
  const projectionDefs = model.projections.map((projection: any) => {
    const def = projection.definition;
    const name = projection.projectionName;
    type Handler = (batch: ReadonlyArray<unknown>) => Effect.Effect<void>;
    const implementation = (run: Built) => implementationOf<{ handle: Handler; rewrite: Handler | undefined }>(run, projection, "projection " + name);
    // The run's implementation, if its Layer has one, read without failing the run.
    const implemented = (run: Built): any => Context.getOrUndefined(run.implementations, projection);
    // A run of inputs to a handler, in one call, each input with a sink for what it writes to streams.
    const handOver = (handler: Handler, inputs: ReadonlyArray<object>, what: string, run: Built) => {
      const sinks = inputs.map((input) => {
        const sink = { entries: [] as Array<unknown>, closed: false };
        inputSinks.set(input, sink);
        return sink;
      });
      try {
        const exit = runInstantly(handler(inputs).pipe(Effect.provideContext(run.context)));
        if (exit === undefined) notPorted("a projection " + what + " handler that waits on something asynchronous");
        if (Exit.isFailure(exit!)) throw Cause.squash(exit!.cause);
      } finally {
        for (const sink of sinks) sink.closed = true;
      }
      return sinks.map((sink) => sink.entries);
    };
    return {
      name,
      from: sourceNames(def.from),
      on: def.on.map((e: any) => e.tag),
      writes: (def.writes ?? []).map((s: any) => s.streamName),
      keyOf: wrapHandlers(def.keyOf, keyedBy),
      project: (givens: ReadonlyArray<any>, run: Built) => {
        const inputs = givens.map((given: any) => {
          const env = given.envelope;
          time.now = Math.max(time.now, env.at ?? time.now);
          return {
            key: refOfKey(def.key, given.key),
            route: given.route ?? undefined,
            source: sourceRef(given.source),
            event: decodeEvent(given.event),
            envelope: decodeEnvelope(env),
            state: sourceState(given.source, given.state),
            position: given.position,
          };
        });
        return handOver(implementation(run).handle, inputs, "write", run);
      },
      // What the binding asks once per run, as upstream reads it from the Layer each build makes:
      // whether this run's implementation has a `rewrite` handler, and its batch (upstream's
      // `batchMillis`, at least 1; the story platform never waits for a batch to fill).
      followsRewrites: (run: Built) => implemented(run)?.rewrite !== undefined,
      batch: (run: Built) => batchMillis(implemented(run)?.options ?? {})?.size,
      // Upstream's Rewritten (Projection.ts): each input as it was given and as it is now.
      rewrite: (givens: ReadonlyArray<any>, run: Built) => {
        const inputs = givens.map((given: any) => ({
          key: refOfKey(def.key, given.key),
          route: given.route ?? undefined,
          source: sourceRef(given.source),
          envelope: decodeEnvelope(given.envelope),
          before: given.before === undefined ? undefined : decodeEvent(given.before),
          after: given.after === undefined ? undefined : decodeEvent(given.after),
          // The source's state now, unless the event is gone (Kernel.ts projectionRewrites).
          state: given.state === null || given.state === undefined ? undefined : sourceState(given.source, given.state),
          position: given.position,
        }));
        const rewrite = implementation(run).rewrite;
        if (rewrite === undefined) throw new Error("the story's layer does not implement the projection " + name + "'s rewrite");
        return handOver(rewrite, inputs, "rewrite", run);
      },
    };
  });
  return { viewDefs, policyDefs, projectionDefs };
};
