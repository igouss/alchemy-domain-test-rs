// The counts `cargo xtask gates full` holds a conformance run to, from report.mjs's results
// under IMPL=wasm: tests passed, of those the ones whose story ran on the wasm runtime (the
// trace names them), failed and skipped. Usage: node scripts/count-wasm.mjs <results dir>
//
// With --untraced, it prints instead, as TOML, each upstream case that did not pass on the wasm
// runtime (passed without it, failed or skipped): its file, relative to ALCHEMY_REPO as
// suites.mjs names it, and its name. They are the cases conformance/traced/ accounts for.
import fs from "node:fs";
import { projects } from "../suites.mjs";

const [dir, mode] = process.argv.slice(2);
const report = JSON.parse(fs.readFileSync(`${dir}/wasm-story.json`, "utf8"));
const trace = fs
  .readFileSync(`${dir}/wasm-story.trace.jsonl`, "utf8")
  .trim()
  .split("\n")
  .map((line) => JSON.parse(line));
const ran = new Set(trace.filter((t) => t.ranWasm).map((t) => `${t.file}::${t.test}`));
const upstream = projects.flatMap((project) => project.files.map((file) => `${project.dir}/${file}`));
const counts = { passed: 0, ranOnWasm: 0, failed: 0, skipped: 0 };
const untraced = [];
for (const file of report.testResults) {
  const named = upstream.find((path) => file.name.endsWith(`/${path}`));
  for (const test of file.assertionResults) {
    let onWasm = false;
    if (test.status === "passed") {
      counts.passed++;
      const names = [test.title, test.fullName, [...test.ancestorTitles, test.title].join(" > ")];
      onWasm = names.some((name) => ran.has(`${file.name}::${name}`));
      if (onWasm) counts.ranOnWasm++;
    } else if (test.status === "failed") {
      counts.failed++;
    } else {
      counts.skipped++;
    }
    if (!onWasm && named) untraced.push({ file: named, name: test.fullName });
  }
}
if (mode === "--untraced") {
  for (const { file, name } of untraced) {
    console.log(`[[case]]\nfile = ${JSON.stringify(file)}\nname = ${JSON.stringify(name)}\n`);
  }
} else {
  console.log(JSON.stringify(counts));
}
