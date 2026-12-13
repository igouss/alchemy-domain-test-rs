// The upstream checkout the tests are read from (read-only): ALCHEMY_REPO, which has no default.
// Shared by vitest.config.ts, scripts/report.mjs and scripts/materialize-tag.mjs.
import path from "node:path";

export function upstreamRepo() {
  const repo = process.env.ALCHEMY_REPO;
  if (!repo) {
    throw new Error(
      "ALCHEMY_REPO is not set: point it at a checkout of https://github.com/alchemy-run/alchemy, at the commit conformance/upstream.toml names",
    );
  }
  return path.resolve(repo);
}
