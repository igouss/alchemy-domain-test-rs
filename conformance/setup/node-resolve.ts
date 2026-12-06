/**
 * Node-level twin of the vite resolve plugin in vitest.config.ts.
 *
 * Upstream's Verify/Prove/Explore load the model's source files themselves with a
 * native `import(fileUrl)` (node_modules/@alchemy.run/domain/src/Prove/internal/Source.ts),
 * which bypasses vite. Those files live in the read-only ALCHEMY_REPO checkout, which
 * has no node_modules, so their bare imports ("@alchemy.run/domain", "effect/Schema")
 * would not resolve. This hook resolves bare imports from outside this project as if
 * they were imported from here, and applies the same IMPL seam for
 * "@alchemy.run/domain/Story". Registered once per worker thread (setupFiles).
 */
import { registerHooks } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const anchor = pathToFileURL(path.join(here, "vitest.config.ts")).href;
const hereUrl = pathToFileURL(here + path.sep).href;
const shimUrl = pathToFileURL(path.join(here, "shim/Story.ts")).href;
const impl = process.env.IMPL ?? "wasm";

const isBare = (s: string) =>
  !s.startsWith(".") && !s.startsWith("/") && !s.startsWith("file:") && !s.startsWith("node:") && !s.startsWith("data:");

const key = Symbol.for("alchemy-domain-conformance.node-resolve");
const g = globalThis as Record<symbol, unknown>;
if (g[key] === undefined) {
  g[key] = true;
  registerHooks({
    resolve(specifier, context, nextResolve) {
      if (specifier === "@alchemy.run/domain/Story" && impl === "wasm") {
        return { url: shimUrl, shortCircuit: true };
      }
      if (specifier === "@upstream/domain/Story") {
        return nextResolve("@alchemy.run/domain/Story", { ...context, parentURL: anchor });
      }
      const parent = context.parentURL;
      if (parent !== undefined && parent.startsWith("file:") && !parent.startsWith(hereUrl) && isBare(specifier)) {
        return nextResolve(specifier, { ...context, parentURL: anchor });
      }
      return nextResolve(specifier, context);
    },
  });
}
