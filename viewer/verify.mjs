// Command-line check: re-simulate a log with the WebAssembly engine and
// compare the state hash with the one in the log.
//
//   node verify.mjs sample/sample.json
import { readFile } from 'node:fs/promises';
import { loadEngine, simulate } from './replay.js';

const path = process.argv[2];
if (!path) {
  console.error('usage: node verify.mjs <log.json>');
  process.exit(2);
}
const wc = await loadEngine(await readFile(new URL('./engine.wasm', import.meta.url)));
const log = JSON.parse(await readFile(path, 'utf8'));
const run = simulate(wc, log);
console.log(`frames simulated: ${run.count - 1}`);
console.log(`hash in log:      ${log.final_hash}`);
console.log(`hash from wasm:   ${run.hash}`);
for (const p of run.problems) console.log('problem: ' + p);
const good = run.hashOk && run.problems.length === 0;
console.log(good ? 'OK: the replay matches the log' : 'FAILED: the replay does not match the log');
process.exit(good ? 0 : 1);
