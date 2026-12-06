/** The wasm-compiled Rust runtime (wasm/pkg), loaded once, and again after a panic. */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmEntry = path.resolve(here, "../../../wasm/pkg/alchemy_domain_test_wasm.js");

/** The binding's module, as wasm-bindgen declares it (wasm/pkg). */
export type Wasm = typeof import("../../../wasm/pkg/alchemy_domain_test_wasm.js");
/** What a policy or saga handler acts through. */
export type Fx = import("../../../wasm/pkg/alchemy_domain_test_wasm.js").Fx;
let wasmModule: Promise<Wasm> | undefined;
let loads = 0;
const nativeImport = (url: string): Promise<Wasm> => import(/* @vite-ignore */ url);
export const loadWasm = (): Promise<Wasm> => {
  if (!wasmModule) {
    if (!fs.existsSync(wasmEntry)) {
      return Promise.reject(new Error(`conformance shim: ${wasmEntry} is missing; run wasm/build.sh (npm run build:wasm)`));
    }
    loads++;
    // After a panic the instance is unusable: a fresh query loads a fresh instance.
    wasmModule = nativeImport(pathToFileURL(wasmEntry).href + (loads > 1 ? "?instance=" + loads : ""));
  }
  return wasmModule;
};
/** Forgets the loaded instance (after a panic): the next load is a fresh one. */
export const forgetWasm = () => {
  wasmModule = undefined;
};
