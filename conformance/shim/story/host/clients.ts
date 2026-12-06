/** The clients of the model's aggregates, views, streams, projections and decisions. */
import * as Domain from "@alchemy.run/domain";
import * as Context from "effect/Context";
import * as DateTime from "effect/DateTime";
import * as Duration from "effect/Duration";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
// Pure helpers of upstream's kernel: the id a ref names.
import { targetId } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
// Upstream's defect for an append by anything but the stream's writer, handling its input (Model.ts).
import { DefinitionError, ForeignAppend } from "../../../node_modules/@alchemy.run/domain/lib/DefinitionError.js";
import { fxCall } from "../fx.ts";
import { dieNP } from "../notPorted.ts";
import type { Session } from "../session.ts";
import { codecOf, encodeInstance } from "../values.ts";

/**
 * Sending a command through the runtime, from a policy or a saga: under the caller's `commandId`
 * when it names one (sent again under it, the runtime answers its first receipt), and why it was
 * refused: upstream's `CommandIdReused` for an id sent before with another command, else the
 * command's own rejection.
 */
const sender = (session: Session) => {
  const { carried, encodeCommand, decodeRejection } = session;
  const sent = (command: any, sendOptions?: { readonly commandId?: string }) =>
    Effect.gen(function* () {
      const encoded = yield* Effect.try({ try: () => encodeCommand(command), catch: (e) => e }).pipe(Effect.orDie);
      const services = yield* carried;
      const options = sendOptions?.commandId === undefined ? {} : { commandId: sendOptions.commandId };
      return yield* fxCall((fx) => fx.send(encoded, services, options));
    });
  const refusal = (cls: any, error: any) =>
    error?._tag === "CommandIdReused" ? new Domain.CommandIdReused({ commandId: error.commandId }) : decodeRejection(cls, error);
  return { sent, refusal };
};

/** Each aggregate's client: send, schedule, unschedule, get, rewrite and compact through the runtime. */
export const hostAggregates = (session: Session) => {
  const { model, carried, encodeCommand, decodeState, decodeEvent } = session;
  const { sent, refusal } = sender(session);
  for (const aggregate of model.aggregates) {
    const name = aggregate.aggregateName;
    const client = {
      send: (command: any, sendOptions?: any) =>
        Effect.gen(function* () {
          const answer = yield* sent(command, sendOptions);
          const cls = model.commandClass.get(command._tag)!.cls;
          if (!answer.ok) return yield* Effect.fail(refusal(cls, answer.error));
          const reply = cls.reply && answer.value !== undefined && answer.value !== null ? codecOf(cls.reply).decode(answer.value) : undefined;
          return { stream: answer.stream, version: answer.version, events: answer.events.map(decodeEvent), reply, commits: answer.commits };
        }),
      schedule: (command: any, scheduleOptions: any) =>
        Effect.gen(function* () {
          const encoded = yield* Effect.try({ try: () => encodeCommand(command), catch: (e) => e }).pipe(Effect.orDie);
          const due =
            scheduleOptions.at !== undefined
              ? { at: DateTime.toEpochMillis(scheduleOptions.at) }
              : { after: Duration.toMillis(Duration.fromInputUnsafe(scheduleOptions.after)) };
          const id = scheduleOptions?.commandId === undefined ? {} : { commandId: String(scheduleOptions.commandId) };
          const services = yield* carried;
          const answer: any = yield* fxCall((fx) => fx.schedule(encoded, { ...due, ...id }, services));
          return { commandId: answer.commandId, at: DateTime.makeUnsafe(answer.at) };
        }),
      unschedule: (target: unknown, commandId: string) =>
        Effect.gen(function* () {
          const answer: any = yield* fxCall((fx) => fx.unschedule(name, targetId(target), commandId));
          if (answer.ok) return;
          // The runtime's UnscheduleError, as upstream's error classes (Aggregate.ts).
          const { _tag, ...fields } = answer.error;
          const errors: Record<string, any> = { AlreadyExecuted: Domain.AlreadyExecuted, AlreadyCancelled: Domain.AlreadyCancelled, NotScheduled: Domain.NotScheduled };
          return yield* Effect.fail(new errors[_tag](fields));
        }),
      import: () => dieNP("import"),
      get: (target: unknown) =>
        session.queryReading !== undefined
          ? Effect.sync(() => decodeState(aggregate, session.queryReading!.states[name]?.[targetId(target)] ?? codecOf(aggregate.definition.state).encode(aggregate.definition.initial)))
          : Effect.map(fxCall((fx) => fx.state(name, targetId(target))), (json) => decodeState(aggregate, json)),
      rewrite: (target: unknown, rewrite: any, rewriteOptions?: any) =>
        Effect.gen(function* () {
          const input = yield* Effect.try({ try: () => encodeInstance(rewrite), catch: (e) => e }).pipe(Effect.orDie);
          // Upstream's Rewrite.Options: run again under a rewriteId it has seen, the runtime answers the first receipt.
          const options = rewriteOptions?.rewriteId === undefined ? {} : { rewriteId: rewriteOptions.rewriteId };
          const answer: any = yield* fxCall((fx) => fx.rewrite(name, targetId(target), rewrite._tag, input, options));
          if (!answer.ok) {
            const { _tag, ...fields } = answer.error;
            return yield* Effect.fail(new Domain.InvariantBroken(fields));
          }
          return answer.value;
        }),
      // The runtime rebuilds every view and projection before fx.rewrite resolves
      // (src/runtime/rewrite/), so a receipt's rewrite has been followed everywhere.
      rewritten: (_receipt: unknown) => Effect.void,
      compact: (target: unknown, compaction: any) =>
        Effect.gen(function* () {
          const answer: any = yield* fxCall((fx) => fx.compact(name, targetId(target), compaction.compactionName));
          if (!answer.ok) {
            const { _tag, ...fields } = answer.error;
            return yield* Effect.fail(new Domain.CompactionLossy(fields));
          }
          return answer.value;
        }),
    };
    session.hostContext = Context.add(session.hostContext, aggregate, client);
  }
};

/** Each view's host: get only. */
export const hostViews = (session: Session) => {
  const { model } = session;
  const viewKeyString = (key: unknown) => targetId(key);
  for (const view of model.views) {
    const no = (what: string) => () => dieNP("a view's " + what);
    session.hostContext = Context.add(session.hostContext, view, {
      get: (key: unknown, getOptions?: any) =>
        Effect.gen(function* () {
          // atLeast (a receipt): upstream waits until the view has applied that write. The
          // Rust runtime folds views when events commit (src/runtime/inner.rs, record), so a
          // write that has a receipt is already in every view: a read now is at least at it.
          // A query's handler reads the model as the binding handed it over, at once.
          const json = session.queryReading !== undefined ? session.queryReading.views[view.viewName]?.[viewKeyString(key)] : yield* fxCall((fx) => fx.view(view.viewName, viewKeyString(key)));
          return json === undefined || json === null ? Option.none() : Option.some(codecOf(view.definition.state).decode(json));
        }),
      history: dieNP("a view's history"),
      snapshot: no("snapshot"),
      waitFor: no("waitFor"),
      watch: no("watch"),
      watchEach: no("watchEach"),
      events: no("events"),
      list: no("list (emitted events)"),
    });
  }
};

// Streams: a projection's handler appends for the input it is handling, or rewrites what it
// appended for it, in either handler (Model.ts streamHost). Each input the binding hands a
// handler has a sink; writes go there, in order, and back to the runtime, which applies them
// and checks the stream is one the projection writes. A write with anything else dies as
// upstream's does.
export const hostStreams = (session: Session) => {
  const { model, inputSinks } = session;
  for (const stream of model.streams) {
    const no = (what: string) => (..._args: Array<unknown>) => dieNP("reading a stream outside a story step (" + stream.streamName + "." + what + ")");
    session.hostContext = Context.add(session.hostContext, stream, {
      append: (origin: unknown, ...events: ReadonlyArray<any>) =>
        Effect.suspend(() => {
          const sink = typeof origin === "object" && origin !== null ? inputSinks.get(origin) : undefined;
          if (sink === undefined || sink.closed) return Effect.die(new DefinitionError({ reason: new ForeignAppend({ stream: stream.streamName }) }));
          for (const event of events) sink.entries.push({ stream: stream.streamName, event: encodeInstance(event) });
          return Effect.void;
        }),
      // The events that take the place of those appended for the input (Platform.ts
      // reviseEntries, in the runtime).
      rewrite: (origin: unknown, ...events: ReadonlyArray<any>) =>
        Effect.suspend(() => {
          const sink = typeof origin === "object" && origin !== null ? inputSinks.get(origin) : undefined;
          if (sink === undefined || sink.closed) return Effect.die(new DefinitionError({ reason: new ForeignAppend({ stream: stream.streamName }) }));
          sink.entries.push({ stream: stream.streamName, events: events.map(encodeInstance) });
          return Effect.void;
        }),
      peek: no("peek"),
      watch: no("watch"),
      events: no("events"),
      list: no("list"),
    });
  }
};

/** A projection's Progress service exists, and dies "not ported" when used. */
export const hostProgress = (session: Session) => {
  const { domain } = session;
  const dying = (what: string) =>
    new Proxy({}, { get: (_, key) => (typeof key === "symbol" || key === "then" ? undefined : (..._args: Array<unknown>) => dieNP(what + " (" + String(key) + ")")) });
  for (const projection of domain.definitions.projections ?? []) {
    if (projection.Progress) session.hostContext = Context.add(session.hostContext, projection.Progress, dying("projections (" + projection.projectionName + ")"));
  }
};

/** Each decision's client: `send` goes through the runtime like any command. */
export const hostDecisions = (session: Session) => {
  const { model, decodeEvent } = session;
  const { sent, refusal } = sender(session);
  for (const decision of model.decisions) {
    session.hostContext = Context.add(session.hostContext, decision, {
      send: (command: any, sendOptions?: any) =>
        Effect.gen(function* () {
          const answer = yield* sent(command, sendOptions);
          const cls = decision.command;
          if (!answer.ok) return yield* Effect.fail(refusal(cls, answer.error));
          const reply = cls.reply && answer.value !== undefined && answer.value !== null ? codecOf(cls.reply).decode(answer.value) : undefined;
          return { commits: answer.commits, events: answer.events.map(decodeEvent), reply };
        }),
    });
  }
};
