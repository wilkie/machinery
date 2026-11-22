// usage: node run.mjs MODULE.wasm BIOS VGABIOS DISK HD|- STEPS [STATE]
// Runs the 386 AT module (bench/wasm/build.sh) so many instructions and
// prints what the native program prints: the instructions made, the
// time, a hash of the saved state; and the host's time for it.
import { readFileSync, writeFileSync } from 'node:fs';

const [mod, bios, vga, disk, hd, steps, state] = process.argv.slice(2);
// The JIT core's host side (`machine-jit`, `wasm_engine.rs`): a run's
// bytes made a module, linked to the emulator's memory and table, its
// function put in the table; its index is the run's code.
let x;
const installed = [];
const free = [];
let compiled = 0, failed = 0, installMs = 0, moduleBytes = 0;
const env = {
  machine_jit_install(ptr, len) {
    try {
      const t = process.hrtime.bigint();
      const bytes = new Uint8Array(x.memory.buffer, ptr, len).slice();
      moduleBytes += len;
      const run = new WebAssembly.Instance(new WebAssembly.Module(bytes), { env: { memory: x.memory, table: x.__indirect_function_table } }).exports.run;
      let i = free.pop();
      if (i === undefined) i = x.__indirect_function_table.grow(1);
      x.__indirect_function_table.set(i, run);
      installed.push(i);
      compiled++;
      installMs += Number(process.hrtime.bigint() - t) / 1e6;
      return i;
    } catch (e) {
      if (failed++ === 0) console.error(`a run's module was refused: ${e}`);
      return 0;
    }
  },
  machine_jit_clear() {
    for (const i of installed) {
      x.__indirect_function_table.set(i, null);
      free.push(i);
    }
    installed.length = 0;
  },
};
const { instance } = await WebAssembly.instantiate(readFileSync(mod), { env });
x = instance.exports;
const put = (path) => {
  if (path === '-') return [0, 0];
  const bytes = readFileSync(path);
  const p = x.at_alloc(bytes.length);
  new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
  return [p, bytes.length];
};
x.at_new(...put(bios), ...put(vga), ...put(disk), ...put(hd));
// (STATE: from that saved state, what is observed recorded.)
if (state && !x.at_resume(...put(state))) throw new Error('the saved state does not load');
// (`AT386_HOT`: the entries before a run is compiled.)
if (process.env.AT386_HOT) x.at_set_hot(Number(process.env.AT386_HOT));
const t0 = process.hrtime.bigint();
const made = x.at_run(BigInt(steps));
const ms = Number(process.hrtime.bigint() - t0) / 1e6;
const hex = (n) => BigInt.asUintN(64, n).toString(16).padStart(16, '0');
console.log(`instructions ${made} now ${BigInt.asUintN(64, x.at_now())} state ${hex(x.at_state_hash())}${state ? ` observed ${hex(x.at_observed())}` : ''}`);
// (`AT386_SAVE`: the saved state written there, as the native program writes it.)
if (process.env.AT386_SAVE) {
  const p = x.at_state();
  writeFileSync(process.env.AT386_SAVE, new Uint8Array(x.memory.buffer, p, x.at_state_len()));
}
// (`AT386_PLACE`: where the processor is, as the native program prints it.)
if (process.env.AT386_PLACE) {
  const p = x.at_place();
  console.log(new TextDecoder().decode(new Uint8Array(x.memory.buffer, p, x.at_place_len())));
}
console.error(`${(Number(made) / ms / 1e3).toFixed(2)} M instructions a second (${ms.toFixed(0)} ms); runs compiled ${compiled}, refused ${failed}; making their modules ${installMs.toFixed(0)} ms (${(installMs / Math.max(compiled, 1)).toFixed(2)} ms and ${(moduleBytes / Math.max(compiled, 1) / 1024).toFixed(1)} KB a run)`);
