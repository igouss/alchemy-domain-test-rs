/**
 * A story's steps, for the binding: values encoded by their own schemas, and the checks the
 * runtime cannot make (on a DateTime, a class instance, a function) run here on decoded values.
 */
import * as Upstream from "@upstream/domain/Story";
import * as Cause from "effect/Cause";
import * as DateTime from "effect/DateTime";
import * as Duration from "effect/Duration";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
// Pure helpers of upstream's kernel: how an effect is run at once, and the id a ref names.
import { runInstantly, targetId } from "../../node_modules/@alchemy.run/domain/lib/internal.js";
import type { Model } from "./model.ts";
import { notPorted } from "./notPorted.ts";
import type { Outcome } from "./run.ts";
import type { Session } from "./session.ts";
import { codecOf, encodeInstance, encodeSagaInput, isOrder, normalize, OrderTypeId, partial, passValue, queryInputCodec } from "./values.ts";

/** The not-ported features a story's steps use, before anything runs. */
export const stepFeaturesOf = (model: Model, steps: ReadonlyArray<any>): Array<string> => {
  const out = new Set<string>();
  const stepNames: Record<string, string> = {
    Probe: "Story.probe",
    Loose: "Story.loose",
  };
  for (const s of steps) {
    if (stepNames[s._tag]) out.add(stepNames[s._tag]!);
  }
  return [...out];
};

/** The steps as the binding reads them, or the not-ported feature one of them uses. */
export const translateSteps = (session: Session, steps: ReadonlyArray<any>): Array<unknown> | Outcome => {
  const { wasm, model, handles, provideTags, stubbed, decodeState, decodeEvent } = session;
  const translated: Array<unknown> = [];
  let lastCommand: any;
  const expectedEvents = (items: ReadonlyArray<unknown>): Array<unknown> =>
    items.map((item: any) =>
      isOrder(item) ? (item as any)[OrderTypeId] === "any" ? wasm.anyOrder(expectedEvents(item.items)) : wasm.inOrder(expectedEvents(item.items)) : encodeInstance(item),
    );
  const refOf = (ref: any) => ({ aggregate: ref.aggregate, id: String(ref.id) });
  const opOf = (s: any) => ({ system: s.op.system, operation: s.op.op, ...(s.tag !== undefined ? { tag: s.tag } : {}) });
  // A plain-JSON expected state goes to the runtime's own partial match; anything else (a
  // DateTime, a class instance, a function) is upstream's partial or check, run here.
  const isPlainJson = (v: unknown): boolean =>
    v === null || ["string", "number", "boolean"].includes(typeof v) ||
    (Array.isArray(v) ? v.every(isPlainJson) : typeof v === "object" && Object.getPrototypeOf(v) === Object.prototype && Object.values(v as object).every(isPlainJson));
  const stateStep = (base: Record<string, unknown>, decode: (json: unknown) => unknown, expected: unknown) =>
    typeof expected !== "function" && isPlainJson(expected) ? { ...base, partial: expected } : { ...base, check: stateCheck(decode, expected) };
  const stateCheck = (decode: (json: unknown) => unknown, expected: unknown) => (json: unknown) => {
    const value = decode(json);
    if (typeof expected === "function") {
      (expected as (v: unknown) => void)(value);
      return true;
    }
    return partial(expected, value);
  };
  for (const s of steps) {
    switch (s._tag) {
      case "Given": {
        translated.push({ _tag: "Given", ...refOf(s.ref), events: s.events.map(encodeInstance) });
        break;
      }
      case "When": {
        lastCommand = model.commandClass.get(s.command._tag)?.cls;
        const command = lastCommand ? encodeInstance(s.command) : normalize(s.command);
        translated.push({ _tag: "When", command, ...(s.commandId === undefined ? {} : { commandId: s.commandId }) });
        break;
      }
      case "Then":
        translated.push({ _tag: "Then", ...refOf(s.ref), events: expectedEvents(s.events) });
        break;
      case "Rejected":
        translated.push({ _tag: "Rejected", rejection: encodeInstance(s.rejection) });
        break;
      case "Replied": {
        let reply: unknown = normalize(s.reply);
        if (lastCommand?.reply) {
          try {
            reply = codecOf(lastCommand.reply).encode(s.reply);
          } catch {
            // Not a reply of the command: compare it as it is.
          }
        }
        translated.push({ _tag: "Replied", reply });
        break;
      }
      case "State": {
        const aggregate = model.aggByName.get(s.ref.aggregate);
        translated.push(stateStep({ _tag: "State", ...refOf(s.ref) }, (json) => decodeState(aggregate, json), s.expected));
        break;
      }
      case "View": {
        const key = targetId(s.key);
        if (s.expected === Upstream.Story.none) translated.push({ _tag: "View", view: s.view.viewName, key, none: true });
        else translated.push(stateStep({ _tag: "View", view: s.view.viewName, key }, (json) => codecOf(s.view.definition.state).decode(json), s.expected));
        break;
      }
      case "Emitted": {
        const key = targetId(s.key);
        const viewDef = s.view.definition;
        if (typeof s.expected === "function") {
          const assert = s.expected as (entries: ReadonlyArray<unknown>) => void;
          translated.push({
            _tag: "Emitted",
            view: s.view.viewName,
            key,
            check: (entries: ReadonlyArray<any>) => {
              assert(
                entries.map((e) => ({
                  event: decodeEvent(e.event),
                  state: viewDef.state && e.state !== null ? codecOf(viewDef.state).decode(e.state) : e.state,
                })),
              );
              return true;
            },
          });
        } else {
          const expected = (s.expected as ReadonlyArray<any>).map((e) =>
            e !== null && typeof e === "object" && model.eventClass.get(e._tag) !== undefined && e instanceof model.eventClass.get(e._tag) ? encodeInstance(e) : e,
          );
          if (!expected.every(isPlainJson)) return { kind: "not-ported", feature: "Story.emitted expecting values that are not plain JSON", ranWasm: false };
          translated.push({ _tag: "Emitted", view: s.view.viewName, key, events: expected });
        }
        break;
      }
      case "Call":
        // Plain-JSON arguments go to the runtime's partial match, as a plain-JSON state does.
        translated.push(
          typeof s.args !== "function" && isPlainJson(s.args)
            ? { _tag: "Call", ...opOf(s), args: s.args }
            : { _tag: "Call", ...opOf(s), check: (args: unknown) => partial(s.args, args) },
        );
        break;
      case "Answer": {
        const exit = s.exit as Exit.Exit<unknown, unknown>;
        const system = stubbed.get(s.op.system);
        const spec = system?.ops?.[s.op.op];
        let out: unknown;
        if (Exit.isSuccess(exit)) {
          const schema = spec ? (spec.success === undefined ? Schema.Void : "ast" in spec.success ? spec.success : Schema.Struct(spec.success)) : undefined;
          let value: unknown = normalize(exit.value);
          if (schema) {
            try {
              value = codecOf(schema).encode(exit.value);
            } catch {
              // As it is: the runtime compares nothing of it.
            }
          }
          out = { _tag: "Success", value };
        } else {
          const error = Cause.findErrorOption(exit.cause);
          if (Option.isSome(error)) {
            const e: any = error.value;
            let json: unknown;
            try {
              json = e !== null && typeof e === "object" && "_tag" in e ? encodeInstance(e) : normalize(e);
            } catch {
              json = normalize(e);
            }
            out = { _tag: "Failure", error: json };
          } else out = { _tag: "Die", defect: Cause.squash(exit.cause) };
        }
        translated.push({ _tag: "Answer", ...opOf(s), exit: out });
        break;
      }
      case "Returned": {
        const e = s.expected;
        let expected: unknown;
        if (e._tag === "Died") expected = { _tag: "Died" };
        else if (e._tag === "Success") expected = { _tag: "Success", value: normalize(e.value) };
        else {
          let json: unknown;
          try {
            json = e.error !== null && typeof e.error === "object" && "_tag" in e.error ? encodeInstance(e.error) : normalize(e.error);
          } catch {
            json = normalize(e.error);
          }
          expected = { _tag: "Failure", error: json };
        }
        translated.push({ _tag: "Returned", ...opOf(s), expected });
        break;
      }
      case "Clock": {
        const at = s.at;
        translated.push({ _tag: "Clock", at: DateTime.isDateTime(at) ? DateTime.toEpochMillis(at) : at });
        break;
      }
      case "Advance": {
        const by = Option.getOrUndefined(Duration.fromInput(s.by));
        // What is not a finite duration goes to the binding as it is: it judges it.
        translated.push({ _tag: "Advance", by: by === undefined || !Duration.isFinite(by) ? s.by : Duration.toMillis(by) });
        break;
      }
      case "Provide": {
        const key = s.service.key as string;
        provideTags.set(key, s.service);
        if (s.make === undefined) translated.push({ _tag: "Provide", key, value: passValue(handles, s.value) });
        else
          translated.push({
            _tag: "Provide",
            key,
            make: ({ command, refs }: any) => {
              const cls = model.commandClass.get(command._tag)?.cls;
              const decoded = cls ? codecOf(cls).decode(command) : command;
              // Every instance the command names, as the runtime routed it (upstream's instancesOf).
              const upstreamRefs = refs.map((r: any) => model.aggByName.get(r.aggregate)?.ref(r.id) ?? r);
              const exit = runInstantly(s.make({ command: decoded, refs: upstreamRefs }) as Effect.Effect<unknown, unknown>);
              if (exit === undefined) notPorted("a provideWith whose make waits on something asynchronous");
              if (Exit.isSuccess(exit!)) return { ok: true, value: passValue(handles, exit!.value) };
              return { ok: false, error: String(Cause.squash(exit!.cause)) };
            },
          });
        break;
      }
      case "Start":
        translated.push({ _tag: "Start", saga: s.saga.sagaName, key: targetId(s.key), input: encodeSagaInput(s.saga, s.input) });
        break;
      case "Signal": {
        const deferred = s.deferred;
        translated.push({
          _tag: "Signal",
          saga: s.saga.sagaName,
          key: targetId(s.key),
          signal: deferred.name,
          value: codecOf(deferred.successSchema).encode(s.value) ?? null,
        });
        break;
      }
      case "Saga": {
        const e = s.expected;
        let expected: any;
        if (e._tag === "Completed") {
          const schema = s.saga.definition.result ? Schema.Struct(s.saga.definition.result) : undefined;
          expected = { _tag: "Completed", result: schema ? codecOf(schema).encode(e.result) : normalize(e.result) };
        } else if (e._tag === "Rejected") expected = { _tag: "Rejected", rejection: encodeInstance(e.rejection) };
        else if (e._tag === "Died" && "defect" in e) expected = { _tag: "Died", defect: String(e.defect) };
        else expected = { _tag: e._tag };
        translated.push({ _tag: "Saga", saga: s.saga.sagaName, key: targetId(s.key), expected });
        break;
      }
      case "Query": {
        // The input and the answer cross as JSON, through the query's own schemas.
        const query = s.query;
        const base: any = { _tag: "Query", query: query.queryName, input: queryInputCodec(query).encode(s.input) };
        if (s.page !== undefined) base.page = { ...(s.page.after !== undefined ? { after: s.page.after } : {}), ...(s.page.take !== undefined ? { take: s.page.take } : {}) };
        if (s.expected === undefined) translated.push(base);
        else if (typeof s.expected === "function") {
          const assert = s.expected as (result: unknown) => void;
          const codec = codecOf(query.rpc.successSchema);
          translated.push({ ...base, check: (json: unknown) => void assert(codec.decode(json)) });
        } else {
          const expected = query.definition.paged ? (s.expected as ReadonlyArray<unknown>) : s.expected;
          if (!isPlainJson(expected)) return { kind: "not-ported", feature: "Story.query expecting values that are not plain JSON", ranWasm: false };
          translated.push({ ...base, ...(query.definition.paged ? { rows: expected } : { partial: expected }) });
        }
        break;
      }
      case "Rewrite":
      case "Compact": {
        // Upstream's `quietly` is @internal: only Verify (Verify/internal/Histories.ts) uses it, through
        // upstream's own Story. The binding's Rewrite and Compact steps take no `quiet`.
        if (s.quiet) return { kind: "not-ported", feature: "Story.quietly (a rewrite step no then sees)", ranWasm: false };
        translated.push(
          s._tag === "Rewrite"
            ? { _tag: "Rewrite", ...refOf(s.ref), rewrite: s.rewrite._tag, input: encodeInstance(s.rewrite) }
            : { _tag: "Compact", ...refOf(s.ref), compaction: s.compaction.compactionName },
        );
        break;
      }
      case "Shred":
        translated.push({ _tag: "Shred", subject: s.subject });
        break;
      case "Streamed":
        // Upstream compares the encoded entries with equality.
        translated.push({ _tag: "Streamed", stream: s.stream.streamName, key: targetId(s.key), events: s.events.map(encodeInstance) });
        break;
      default:
        // Probe, Loose: the binding says NOT_PORTED.
        translated.push({ _tag: s._tag });
    }
  }
  return translated;
};
