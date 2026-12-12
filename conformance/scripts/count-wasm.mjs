// The counts `cargo xtask gates full` holds a conformance run to, from report.mjs's results
// under IMPL=wasm: tests passed, of those the ones whose story ran on the wasm runtime (the
// trace names them), failed and skipped. Usage: node scripts/count-wasm.mjs <results dir>
import fs from "node:fs";

const dir = process.argv[2];
const report = JSON.parse(fs.readFileSync(`${dir}/wasm-story.json`, "utf8"));
const trace = fs
  .readFileSync(`${dir}/wasm-story.trace.jsonl`, "utf8")
  .trim()
  .split("\n")
  .map((line) => JSON.parse(line));
const ran = new Set(trace.filter((t) => t.ranWasm).map((t) => `${t.file}::${t.test}`));
const counts = { passed: 0, ranOnWasm: 0, failed: 0, skipped: 0 };
for (const file of report.testResults) {
  for (const test of file.assertionResults) {
    if (test.status === "passed") {
      counts.passed++;
      const names = [test.title, test.fullName, [...test.ancestorTitles, test.title].join(" > ")];
      if (names.some((name) => ran.has(`${file.name}::${name}`))) counts.ranOnWasm++;
    } else if (test.status === "failed") {
      counts.failed++;
    } else {
      counts.skipped++;
    }
  }
}
console.log(JSON.stringify(counts));
