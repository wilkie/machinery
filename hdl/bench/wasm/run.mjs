// usage: node run.mjs MODULE.wasm BIOS VGABIOS DISK HD|- STEPS
// Runs the 386 AT module (bench/wasm/build.sh) so many instructions and
// prints what the native program prints: the instructions made, the
// time, a hash of the saved state; and the host's time for it.
import { readFileSync } from 'node:fs';

const [mod, bios, vga, disk, hd, steps] = process.argv.slice(2);
const { instance } = await WebAssembly.instantiate(readFileSync(mod), {});
const x = instance.exports;
const put = (path) => {
  if (path === '-') return [0, 0];
  const bytes = readFileSync(path);
  const p = x.at_alloc(bytes.length);
  new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
  return [p, bytes.length];
};
x.at_new(...put(bios), ...put(vga), ...put(disk), ...put(hd));
const t0 = process.hrtime.bigint();
const made = x.at_run(BigInt(steps));
const ms = Number(process.hrtime.bigint() - t0) / 1e6;
const hex = (n) => BigInt.asUintN(64, n).toString(16).padStart(16, '0');
console.log(`instructions ${made} now ${BigInt.asUintN(64, x.at_now())} state ${hex(x.at_state_hash())}`);
console.error(`${(Number(made) / ms / 1e3).toFixed(2)} M instructions a second (${ms.toFixed(0)} ms)`);
