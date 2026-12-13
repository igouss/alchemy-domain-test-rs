#!/usr/bin/env node
// Materializes the upstream test directories at a git ref (default: the tag of the
// npm release under test) into .upstream/<ref>/, read-only on the clone
// (`git archive`), the clone being ALCHEMY_REPO. Then run with ALCHEMY_REPO pointing there:
//
//   npm run upstream:tag                       # ref v2.0.0-beta.88
//   ALCHEMY_REPO=$PWD/.upstream/v2.0.0-beta.88 npm run report
//
// Why: the clone's HEAD is ahead of the npm release (tests that changed since the
// tag fail against the released library), and upstream's prover/explorer resolve a
// model's imports by walking up to the nearest node_modules, which the clone does not
// have. Under .upstream/ that walk finds this project's node_modules.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { upstreamRepo } from "../upstream-repo.mjs";

const here = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const repo = upstreamRepo();
const ref = process.argv[2] ?? "v2.0.0-beta.88";
const paths = [
  // extended by the examples' tsconfig.json, which vite reads when transforming them
  "tsconfig.base.json",
  "packages/integration-tests/test/Domain",
  "packages/domain/test",
  "examples/cloudflare-domain/packages/domain",
  "examples/cluster-domain/packages/domain",
];
const out = path.join(here, ".upstream", ref.replace(/[^\w.-]/g, "_"));
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
const tar = execFileSync("git", ["-C", repo, "archive", "--format=tar", ref, "--", ...paths], {
  maxBuffer: 1 << 30,
});
execFileSync("tar", ["-x", "-C", out], { input: tar });
// packages/domain/test's workspace package, imported by its fixtures.
const scope = path.join(out, "node_modules/@domain-test");
fs.mkdirSync(scope, { recursive: true });
fs.symlinkSync(path.join(out, "packages/domain/test/rules"), path.join(scope, "rules"));
console.log(`materialized ${ref} from ${repo} into ${out}`);
console.log(`run: ALCHEMY_REPO=${out} npm run report`);
