#!/usr/bin/env node
// Runs vitest with the JSON reporter and prints a per-file table of passed / failed /
// skipped tests and the names of the failing tests. Extra arguments go to vitest
// (e.g. `npm run report -- --project integration-domain`).
//
// Writes results/<IMPL>-<SUITE>.json (vitest's JSON), .log (vitest's console output)
// and .md (the table). Exits 0 when the run completed, whatever the test outcome;
// 2 when vitest produced no JSON (a config or startup error).
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { projects } from "../suites.mjs";

const here = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const impl = process.env.IMPL ?? "wasm";
const suite = process.env.SUITE ?? "story";
const repo = path.resolve(process.env.ALCHEMY_REPO ?? "/home/elendal/Projects/github/alchemy");
const outDir = path.join(here, "results");
fs.mkdirSync(outDir, { recursive: true });
const tag = repo.startsWith(path.join(here, ".upstream") + path.sep) ? `-${path.basename(repo)}` : "";
const base = path.join(outDir, `${impl}-${suite}${tag}`);
const jsonFile = `${base}.json`;
fs.rmSync(jsonFile, { force: true });
// The shim appends one line per story it runs (shim/story/trace.ts, TraceRecord).
const traceFile = `${base}.trace.jsonl`;
fs.rmSync(traceFile, { force: true });

const vitest = path.join(here, "node_modules/vitest/vitest.mjs");
const args = [vitest, "run", "--reporter=json", `--outputFile=${jsonFile}`, ...process.argv.slice(2)];
const started = Date.now();
const run = spawnSync(process.execPath, args, {
  cwd: here,
  env: { ...process.env, IMPL: impl, SUITE: suite, CONFORMANCE_TRACE: traceFile },
  encoding: "utf8",
  maxBuffer: 1 << 30,
});
fs.writeFileSync(`${base}.log`, `${run.stdout ?? ""}${run.stderr ?? ""}`);
if (!fs.existsSync(jsonFile)) {
  console.error(`vitest wrote no JSON (exit ${run.status}); see ${base}.log`);
  console.error((run.stderr ?? "").split("\n").slice(-30).join("\n"));
  process.exit(2);
}
const report = JSON.parse(fs.readFileSync(jsonFile, "utf8"));

const rel = (file) =>
  file.startsWith(repo + path.sep) ? path.relative(repo, file) : path.relative(here, file);
const projectOf = (file) => {
  const r = rel(file);
  const p = projects.find((p) => p.files.some((f) => r === path.join(p.dir, f)));
  return p ? p.name : "seam";
};
const firstLine = (s) => (s ?? "").split("\n").find((l) => l.trim() !== "")?.trim() ?? "";
// "Transform failed with 1 error:" and the like say nothing alone: keep the next line too.
const firstLines = (s) =>
  (s ?? "")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l !== "")
    .slice(0, 2)
    .join(" ");

const rows = report.testResults
  .map((f) => {
    const count = (...s) => f.assertionResults.filter((a) => s.includes(a.status)).length;
    const loadError = f.assertionResults.length === 0 && f.status === "failed" ? firstLines(f.message) : "";
    return {
      project: projectOf(f.name),
      file: rel(f.name),
      passed: count("passed"),
      failed: count("failed"),
      skipped: count("skipped", "pending", "todo", "disabled"),
      loadError,
      failures: f.assertionResults
        .filter((a) => a.status === "failed")
        .map((a) => ({ name: a.fullName, why: firstLine((a.failureMessages ?? []).join("\n")) })),
    };
  })
  .sort((a, b) => a.project.localeCompare(b.project) || a.file.localeCompare(b.file));

const total = rows.reduce(
  (t, r) => ({ passed: t.passed + r.passed, failed: t.failed + r.failed, skipped: t.skipped + r.skipped }),
  { passed: 0, failed: 0, skipped: 0 },
);

const lines = [];
lines.push(`# Conformance run: IMPL=${impl} SUITE=${suite}`);
lines.push("");
lines.push(`ALCHEMY_REPO=${repo}  (${((Date.now() - started) / 1000).toFixed(0)}s, vitest exit ${run.status})`);
lines.push("");
lines.push("| project | file | passed | failed | skipped | note |");
lines.push("| --- | --- | ---: | ---: | ---: | --- |");
for (const r of rows) {
  const note = r.loadError ? `LOAD ERROR: ${r.loadError.slice(0, 160)}` : "";
  lines.push(`| ${r.project} | ${r.file} | ${r.passed} | ${r.failed} | ${r.skipped} | ${note.replaceAll("|", "\\|")} |`);
}
lines.push(`| **total** | ${rows.length} files | **${total.passed}** | **${total.failed}** | **${total.skipped}** | |`);
const failing = rows.filter((r) => r.failures.length > 0);
if (failing.length > 0) {
  lines.push("");
  lines.push("## Failing tests");
  for (const r of failing) {
    lines.push("");
    lines.push(`### ${r.file}`);
    for (const f of r.failures) lines.push(`- ${f.name}${f.why ? ` -- ${f.why.slice(0, 200)}` : ""}`);
  }
}
lines.push("");
lines.push("Not run: every other upstream test, accounted for in conformance/upstream.toml and conformance/traced/.");
const text = lines.join("\n");
fs.writeFileSync(`${base}.md`, text + "\n");
console.log(text);
console.log(`\nwrote ${base}.json, ${base}.log, ${base}.md`);
