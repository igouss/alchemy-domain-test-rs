/** Values that cross into the runtime: JSON codecs by schema, redaction, and values passed by handle. */
import * as DateTime from "effect/DateTime";
import * as Redacted from "effect/Redacted";
import * as Schema from "effect/Schema";

/** An event's envelope as the binding hands it over (`at` in epoch ms). */
export type EnvelopeJson = { readonly id: string; readonly stream: string; readonly seq: number; readonly at: number; readonly commandId: string; readonly correlationId: string };
/** An envelope as upstream's handlers get it (Aggregate.Envelope): `at` a `DateTime`. */
export const decodeEnvelope = (env: EnvelopeJson) => ({
  id: env.id,
  stream: env.stream,
  seq: env.seq,
  at: DateTime.makeUnsafe(env.at),
  commandId: env.commandId,
  correlationId: env.correlationId,
});

/** Upstream's normalize (Story.ts): DateTime as ISO, redacted kept. */
export const normalize = (value: unknown, redact = false): unknown => {
  if (redact && Redacted.isRedacted(value)) return "<redacted>";
  if (DateTime.isDateTime(value)) return DateTime.formatIso(value);
  if (Array.isArray(value)) return value.map((v) => normalize(v, redact));
  if (value !== null && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(value)) out[key] = normalize((value as any)[key], redact);
    return out;
  }
  return value;
};
/** Upstream's partial match (Story.ts). */
export const partial = (expected: unknown, actual: unknown): boolean => {
  const e = normalize(expected);
  const a = normalize(actual);
  if (e !== null && typeof e === "object" && !Array.isArray(e)) {
    if (a === null || typeof a !== "object") return false;
    return Object.keys(e).every((k) => partial((e as any)[k], (a as any)[k]));
  }
  return JSON.stringify(e) === JSON.stringify(a);
};

export interface Codec {
  readonly encode: (value: unknown) => unknown;
  readonly decode: (json: unknown) => unknown;
}
const codecCache = new WeakMap<object, Codec>();
/** A schema's JSON codec, as the kernel stores values (Kernel.ts jsonCodec). */
/**
 * Redacted values cross to the runtime marked where they are, `{"~redacted": json}`:
 * the runtime compares them by value and prints them as `<redacted>`, as upstream's
 * reports do. Encoding marks them (walking the value beside its JSON), decoding unmarks.
 */
const REDACTED = "~redacted";
const markRedacted = (value: unknown, json: unknown): unknown => {
  if (Redacted.isRedacted(value)) return { [REDACTED]: json };
  if (Array.isArray(value) && Array.isArray(json)) return json.map((item, i) => markRedacted(value[i], item));
  if (value !== null && typeof value === "object" && json !== null && typeof json === "object" && !Array.isArray(json)) {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(json)) out[key] = markRedacted((value as any)[key], (json as any)[key]);
    return out;
  }
  return json;
};
const unmarkRedacted = (json: unknown): unknown => {
  if (Array.isArray(json)) return json.map(unmarkRedacted);
  if (json !== null && typeof json === "object") {
    const keys = Object.keys(json);
    if (keys.length === 1 && keys[0] === REDACTED) return (json as any)[REDACTED];
    const out: Record<string, unknown> = {};
    for (const key of keys) out[key] = unmarkRedacted((json as any)[key]);
    return out;
  }
  return json;
};
export const codecOf = (schema: any): Codec => {
  let codec = codecCache.get(schema);
  if (!codec) {
    const json = Schema.toCodecJson(schema) as any;
    const encode = Schema.encodeUnknownSync(json);
    const decode = Schema.decodeUnknownSync(json);
    codec = { encode: (value: unknown) => markRedacted(value, encode(value)), decode: (value: unknown) => decode(unmarkRedacted(value)) };
    codecCache.set(schema, codec);
  }
  return codec;
};
/** Upstream's encodeInstance (Story.ts): an event, rejection or command by its own class. */
export const encodeInstance = (value: any): unknown => codecOf(value.constructor).encode(value);

export const OrderTypeId = Symbol.for("alchemy/Domain/Story.Order");
export const isOrder = (value: unknown): value is { readonly items: ReadonlyArray<unknown> } =>
  value !== null && typeof value === "object" && OrderTypeId in value;

export const tagOfRejection = (r: any): string | undefined => {
  try {
    return new r({} as never)._tag;
  } catch {
    return undefined;
  }
};

/** The service a Provide step names, by key; values that do not survive JSON go by handle. */
export interface Handles {
  readonly values: Map<string, unknown>;
  next: number;
}
const HandleMark = "~conformance-handle";
export const passValue = (handles: Handles, value: unknown): unknown => {
  let plain = true;
  try {
    const json = JSON.stringify(value);
    plain = json !== undefined && JSON.stringify(JSON.parse(json)) === json && isPlain(value);
  } catch {
    plain = false;
  }
  if (plain) return value;
  const id = "h" + handles.next++;
  handles.values.set(id, value);
  return { [HandleMark]: id };
};
const isPlain = (value: unknown): boolean => {
  if (value === null || typeof value !== "object") return typeof value !== "function" && typeof value !== "symbol" && typeof value !== "bigint";
  if (Array.isArray(value)) return value.every(isPlain);
  const proto = Object.getPrototypeOf(value);
  return (proto === Object.prototype || proto === null) && Object.values(value).every(isPlain);
};
export const takeValue = (handles: Handles, value: any): unknown =>
  value !== null && typeof value === "object" && typeof value[HandleMark] === "string" ? handles.values.get(value[HandleMark]) : value;

/** A query's input, as its `input` fields' schema encodes it. */
export const queryInputCodec = (query: any) => codecOf(Schema.Struct(query.definition.input ?? {}));
export const encodeSagaInput = (saga: any, input: unknown) => codecOf(Schema.Struct(saga.definition.input ?? {})).encode(input ?? {});
