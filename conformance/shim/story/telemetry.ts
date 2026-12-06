/**
 * The runtime's telemetry, forwarded to Effect's: every span the Rust runtime starts becomes a span
 * of the story fiber's tracer, and every metric update an update of upstream's metric of that name
 * (Domain.Telemetry). The shim only forwards: names, kinds, parents, links, attributes, events,
 * outcomes, metric names and attributes all come from the runtime (wasm/docs/the-api/telemetry.md).
 */
import * as Domain from "@alchemy.run/domain";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Metric from "effect/Metric";
import * as Option from "effect/Option";
import * as References from "effect/References";
import * as Tracer from "effect/Tracer";

/** A span as the binding names it: the context the tracer minted for it. */
export type SpanContextJson = { readonly traceId: string; readonly spanId: string; readonly sampled: boolean };
type Attributes = Record<string, unknown>;
/** A span as the runtime starts it (wasm/docs/the-api/telemetry.md). */
type SpanStart = {
  readonly name: string;
  readonly kind: Tracer.SpanKind;
  readonly parent: SpanContextJson | undefined;
  readonly links: ReadonlyArray<{ readonly context: SpanContextJson; readonly attributes: Attributes }>;
  readonly attributes: Attributes;
  readonly at: number;
};
type SpanExit = { readonly _tag: "Success" } | { readonly _tag: "Failure"; readonly error: string } | { readonly _tag: "Defect"; readonly defect: string } | { readonly _tag: "Interrupted" };

/** Upstream's metrics, by name: every metric `Domain.Telemetry` exports. */
const metrics = new Map<string, Metric.Metric<number, unknown>>(
  Object.values(Domain.Telemetry)
    .filter(Metric.isMetric)
    .map((metric) => [(metric as Metric.Metric<number, unknown>).id, metric as Metric.Metric<number, unknown>]),
);

/**
 * Registers a span of the handler running now (one it opened with `Effect.withSpan`, or a Layer's,
 * as Saga.toLayer's observeRun opens around each run) with the story's telemetry, so the runtime can
 * name it as a parent or a link: its context. `undefined` outside a policy or saga run.
 */
export const RegisterSpan = Context.Reference<((span: Tracer.AnySpan) => SpanContextJson) | undefined>("conformance/RegisterSpan", {
  defaultValue: () => undefined,
});

/** Milliseconds on the story's clock, as Effect's span times: nanoseconds. */
const nanos = (millis: number) => BigInt(millis) * 1_000_000n;

const exitOf = (exit: SpanExit): Exit.Exit<unknown, unknown> => {
  switch (exit._tag) {
    case "Success":
      return Exit.void;
    case "Failure":
      return Exit.fail(exit.error);
    case "Defect":
      return Exit.die(exit.defect);
    case "Interrupted":
      return Exit.interrupt();
  }
};

/**
 * One story's telemetry, in the story fiber's context `outer`: the binding's `tracer` (when the
 * fiber traces), `meter` and `parentSpan`; `inSpan`, which makes a span the runtime names the
 * current span of a handler's Effect, so that what the handler annotates lands on it; and
 * `register`, which makes a span of the host's known to the runtime (`RegisterSpan`).
 */
export const makeTelemetry = (outer: Context.Context<never>) => {
  const tracer = Context.get(outer, Tracer.Tracer);
  /**
   * Every span the runtime knows in this story (any of its runs), by its id: those it started, the
   * span the story runs in, and those a handler opened and acts in (`RegisterSpan`).
   */
  const spans = new Map<string, Tracer.AnySpan>();
  const known = (context: SpanContextJson): Tracer.AnySpan => {
    const span = spans.get(context.spanId);
    if (span === undefined) throw new Error("the runtime named a span it was not given: " + context.spanId);
    return span;
  };
  /** A span the runtime started: the only ones it annotates and ends. */
  const started = (context: SpanContextJson): Tracer.Span => {
    const span = known(context);
    if (span._tag !== "Span") throw new Error("the runtime annotated or ended a span it did not start: " + context.spanId);
    return span;
  };
  const register = (span: Tracer.AnySpan): SpanContextJson => {
    spans.set(span.spanId, span);
    return { traceId: span.traceId, spanId: span.spanId, sampled: span.sampled };
  };
  const forwarded = {
    start: (start: SpanStart): SpanContextJson => {
      const parent = start.parent === undefined ? undefined : known(start.parent);
      const span = tracer.span({
        name: start.name,
        parent: parent === undefined ? Option.none() : Option.some(parent),
        annotations: Context.empty(),
        links: start.links.map((link) => ({ span: known(link.context), attributes: link.attributes })),
        startTime: nanos(start.at),
        kind: start.kind,
        root: parent === undefined,
        sampled: parent?.sampled ?? true,
      });
      for (const [key, value] of Object.entries(start.attributes)) span.attribute(key, value);
      return register(span);
    },
    attribute: (context: SpanContextJson, key: string, value: unknown) => started(context).attribute(key, value),
    event: (context: SpanContextJson, name: string, at: number, attributes: Attributes) => started(context).event(name, nanos(at), attributes),
    end: (context: SpanContextJson, at: number, exit: SpanExit) => started(context).end(nanos(at), exitOf(exit)),
  };
  const update = (name: string, value: number, attributes: Record<string, string>) => {
    const metric = metrics.get(name);
    if (metric === undefined) throw new Error("@alchemy.run/domain's Telemetry has no metric " + name);
    Effect.runSync(Metric.update(Metric.withAttributes(metric, attributes), value).pipe(Effect.provideContext(outer)));
  };
  /**
   * A handler's Effect, run in the span the runtime names (`undefined`: none is recorded): the one
   * it runs a policy, a query or a decide in, or the span of the task an adapter's call is made in.
   */
  const inSpan =
    (context: SpanContextJson | undefined) =>
    <A, E, R>(effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> =>
      context === undefined ? effect : effect.pipe(Effect.withParentSpan(known(context)), Effect.withTracer(tracer));
  const traced = Context.get(outer, References.TracerEnabled);
  /** The span the story fiber runs in, which upstream's story continues (Story.ts sets no `root`). */
  const current = Context.getOption(outer, Tracer.ParentSpan);
  const parentSpan =
    traced && Option.isSome(current) && !(current.value._tag === "Span" && Context.get(current.value.annotations, Tracer.DisablePropagation))
      ? register(current.value)
      : undefined;
  return {
    /**
     * What runStory is given: the tracer and the span the story runs in only when the story fiber
     * traces, the meter always.
     */
    options: { ...(traced ? { tracer: forwarded, ...(parentSpan ? { parentSpan } : {}) } : {}), meter: { add: update, record: update } },
    inSpan,
    register,
  };
};
