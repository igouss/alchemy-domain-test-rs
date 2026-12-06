/** What the port (or this shim) does not have: a story that meets it dies "not ported". */
import * as Effect from "effect/Effect";

export const NotPortedMark = "not ported: ";
/** A feature the port (or this shim) does not have: the story dies with it. */
export class NotPorted extends Error {
  readonly _tag = "NotPorted";
  constructor(feature: string) {
    super(NotPortedMark + feature);
    this.name = "NotPorted";
    hits.current?.push(feature);
  }
}
/** Dies with a not-ported feature when run (not when built: building a client is not using it). */
export const dieNP = (feature: string) => Effect.suspend(() => Effect.die(new NotPorted(feature)));
/** The not-ported features the running story ran into (any order, any callback). */
export const hits: { current: Array<string> | undefined } = { current: undefined };
/** The hits of the story that ran last, for its trace line. */
export const lastHits: { current: Array<string> } = { current: [] };

export const notPortedIn = (error: unknown): string | undefined => {
  for (let e: any = error, i = 0; e != null && i < 5; e = e.cause, i++) {
    const message = typeof e === "string" ? e : String(e?.message ?? "");
    const at = message.indexOf(NotPortedMark);
    if (at >= 0 || e?.code === "NOT_PORTED") return at >= 0 ? message.slice(at) : message;
  }
  return undefined;
};

/** Throws a not-ported feature where a callback of the binding runs: the binding rejects the run with it. */
export const notPorted = (feature: string): never => {
  throw new NotPorted(feature);
};
