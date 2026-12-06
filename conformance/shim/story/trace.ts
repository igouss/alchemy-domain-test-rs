/** Instrumentation: how many stories each test ran on the wasm runtime, and a trace line per story. */
import fs from "node:fs";
import { expect } from "vitest";
import { overlaps } from "./fx.ts";
import { lastHits } from "./notPorted.ts";

const tracePath = process.env.CONFORMANCE_TRACE;

/** How many stories each test ran on the wasm runtime, for seam checks. */
export const wasmRuns = { started: 0, finished: 0, byTest: new Map<string, number>() };

export const currentTest = () => {
  try {
    const state = expect.getState();
    return { file: state.testPath ?? "", test: state.currentTestName ?? "" };
  } catch {
    return { file: "", test: "" };
  }
};

export interface TraceRecord {
  readonly file: string;
  readonly test: string;
  /** passed: wasm said ok; failed: wasm reported a StoryFailure; not-ported: died before or while running; error: the binding rejected */
  readonly outcome: "passed" | "failed" | "not-ported" | "error";
  /** Whether the Rust runtime ran the story: runStory returned an outcome, or rejected while running it (CALLBACK, PANIC). */
  readonly ranWasm: boolean;
  /** The model's blocks the port lacks: a model with any is refused, and its stories die "not ported". */
  readonly removed: ReadonlyArray<string>;
  /** Not-ported features the story's own steps use, read from the steps before running. */
  readonly stepFeatures: ReadonlyArray<string>;
  readonly detail?: string;
  /** Every not-ported feature the run met (any order, any callback), first first. */
  readonly hits?: ReadonlyArray<string>;
  /** For a failed story: the order of concurrent work it failed in ([] = the first order run). */
  readonly order?: ReadonlyArray<string>;
  /** Requests a handler made while another of its requests was in flight (see fxCall). */
  readonly overlappingRequests: number;
}
export const trace = (base: Omit<TraceRecord, "overlappingRequests" | "hits">) => {
  const met = [...new Set(lastHits.current)];
  const record: TraceRecord = { ...base, overlappingRequests: overlaps.count, ...(met.length > 0 ? { hits: met } : {}) };
  if (tracePath) fs.appendFileSync(tracePath, JSON.stringify(record) + "\n");
  if (process.env.CONFORMANCE_SEAM_LOG === "1") {
    console.error(`[conformance] wasm story ${record.outcome} (${record.test})${record.detail ? `: ${record.detail.split("\n")[0]}` : ""}`);
  }
};
