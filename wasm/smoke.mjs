// A plain Node smoke test of the wasm binding: node wasm/smoke.mjs (after wasm/build.sh). Each topic
// is a module of wasm/smoke/, run in turn; the panic check is last, since it leaves the module it
// panics in unusable.
import * as counters from "./smoke/counters.mjs";
import * as races from "./smoke/races.mjs";
import * as sagas from "./smoke/sagas.mjs";
import * as binding from "./smoke/binding.mjs";
import * as vault from "./smoke/vault.mjs";
import * as rewrites from "./smoke/rewrites.mjs";
import * as reads from "./smoke/reads.mjs";
import * as decisions from "./smoke/decisions.mjs";
import * as judging from "./smoke/judging.mjs";
import * as routing from "./smoke/routing.mjs";
import * as telemetry from "./smoke/telemetry.mjs";
import * as host from "./smoke/host.mjs";
import * as rugs from "./smoke/rugs.mjs";
import * as panics from "./smoke/panics.mjs";
import { summary } from "./smoke/harness.mjs";

for (const topic of [counters, races, sagas, binding, vault, rewrites, reads, decisions, judging, routing, telemetry, host, rugs, panics]) await topic.run();
process.exit(summary());
