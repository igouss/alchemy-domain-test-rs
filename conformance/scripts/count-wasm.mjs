// The counts `cargo xtask gates full` holds a conformance run to, from report.mjs's results
// under IMPL=wasm: tests passed, of those the ones whose story ran on the wasm runtime (the
// trace names them), failed and skipped. Usage: node scripts/count-wasm.mjs <results dir>
//
// With --cases, it prints instead, as TOML, the checkout the run read upstream's files from
// (`repo`), and each case of an upstream file suites.mjs runs: its file, relative to that
// checkout, its name, and whether it passed on the wasm runtime (`on_wasm`). The gate's
// `traced` check reads them.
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
const cases = [];
const repos = new Set();
for (const file of report.testResults) {
  const named = upstream.find((path) => file.name.endsWith(`/${path}`));
  if (named) repos.add(file.name.slice(0, -named.length - 1));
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
    if (named) cases.push({ file: named, name: test.fullName, onWasm });
  }
}
if (mode === "--cases") {
  if (repos.size !== 1) {
    console.error(`the results read upstream's files from ${repos.size} checkouts`);
    process.exit(1);
  }
  console.log(`repo = ${JSON.stringify([...repos][0])}\n`);
  for (const { file, name, onWasm } of cases) {
    console.log(`[[case]]\nfile = ${JSON.stringify(file)}\nname = ${JSON.stringify(name)}\non_wasm = ${onWasm}\n`);
  }
} else {
  console.log(JSON.stringify(counts));
}
