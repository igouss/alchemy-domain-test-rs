import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vitest/config";
// Plain JS so that scripts/report.mjs can share it.
import { projects } from "./suites.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));

/** The upstream monorepo checkout the tests are read from (read-only). */
const repo = path.resolve(process.env.ALCHEMY_REPO ?? "/home/elendal/Projects/github/alchemy");

/**
 * IMPL=wasm (default): "@alchemy.run/domain/Story" resolves to shim/Story.ts.
 * IMPL=upstream: it resolves to the real npm package.
 */
const impl = process.env.IMPL ?? "wasm";
if (impl !== "wasm" && impl !== "upstream") {
  throw new Error(`IMPL must be "wasm" or "upstream", got ${JSON.stringify(impl)}`);
}

/** SUITE=story (default) | verify | all: which projects of suites.mjs run. */
const suite = process.env.SUITE ?? "story";
if (!["story", "verify", "all"].includes(suite)) {
  throw new Error(`SUITE must be "story", "verify" or "all", got ${JSON.stringify(suite)}`);
}

const shimStory = path.join(here, "shim/Story.ts");
const standInTest = path.join(here, "stand-ins/alchemy-test.ts");
// Bare imports from files outside this project resolve as if imported from here.
const anchor = path.join(here, "vitest.config.ts");

const isBare = (id: string) =>
  !id.startsWith(".") && !id.startsWith("/") && !id.startsWith("\0") && !/^[a-zA-Z]:[\\/]/.test(id) && !id.startsWith("virtual:");

const seam = (): Plugin => ({
  name: "conformance-seam",
  enforce: "pre",
  async resolveId(id, importer, options) {    if (id === "@alchemy.run/domain/Story") {
      if (impl === "wasm") return shimStory;
      return this.resolve(id, anchor, { ...options, skipSelf: true });
    }
    // The real upstream Story module, whatever IMPL is: for the shim to build on.
    if (id === "@upstream/domain/Story") {
      return this.resolve("@alchemy.run/domain/Story", anchor, { ...options, skipSelf: true });
    }
    if (id === "@alchemy.run/test") return standInTest;
    if (importer !== undefined && isBare(id) && !importer.startsWith(here + path.sep)) {
      return this.resolve(id, anchor, { ...options, skipSelf: true });
    }
    return null;
  },
});

export default defineConfig({
  plugins: [seam()],
  cacheDir: path.join(here, "node_modules/.vite"),
  // One tsconfig for every file: upstream's own tsconfig.json files reference projects
  // that a partial checkout (npm run upstream:tag) does not have.
  tsconfig: path.join(here, "tsconfig.json"),
  // ../wasm: the shim imports the wasm runtime's glue (wasm/pkg).
  server: { fs: { allow: [repo, here, path.resolve(here, "../wasm")] } },
  test: {
    // A conformance run reports what happens; it never retries.
    retry: 0,
    setupFiles: [path.join(here, "setup/node-resolve.ts")],
    // Vitest 5 persists transformed modules (with their resolved imports) across runs by
    // default, keyed without IMPL: switching IMPL would then keep the previous mode's
    // resolution of "@alchemy.run/domain/Story". Never reuse transforms here.
    fsModuleCache: false,
    reporters: ["default"],
    projects: [
      ...projects.filter((p) => suite === "all" || p.suite === suite).map((p) => ({
        extends: true as const,
        root: path.join(repo, p.dir),
        cacheDir: path.join(here, "node_modules/.vite"),
        tsconfig: path.join(here, "tsconfig.json"),
        test: {
          name: p.name,
          dir: path.join(repo, p.dir),
          include: p.files,
          testTimeout: p.timeout,
          hookTimeout: p.timeout,
        },
      })),
      {
        extends: true as const,
        test: {
          name: "seam",
          root: here,
          include: ["seam/**/*.test.ts"],
        },
      },
    ],
  },
});
