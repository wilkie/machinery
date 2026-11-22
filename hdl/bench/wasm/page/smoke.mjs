// usage: node smoke.mjs MODULE.wasm BIOS VGABIOS DISK HD|- SECONDS [OUT.ppm] [KEY@SECONDS...]
// The page's emulator object (emu.js) driven without a page: so much
// emulated time run in slices as the worker runs them, keys pressed at
// their times (a KeyboardEvent code, as `Enter@45`), and the last picture
// written as a PPM to look at.
import { readFileSync, writeFileSync } from 'node:fs';
import { createEmulator, keyCodes } from './emu.js';

const [mod, bios, vga, disk, hd, seconds, out, ...keys] = process.argv.slice(2);
const read = (p) => (p === '-' ? new Uint8Array(0) : readFileSync(p));
const emu = await createEmulator(readFileSync(mod), { bios: read(bios), vga: read(vga), disk: read(disk), hd: read(hd) });
const presses = keys.map((k) => k.split('@')).map(([code, at]) => ({ code, at: Number(at), down: false, up: false }));
const t0 = process.hrtime.bigint();
let steps = 0;
while (emu.seconds() < Number(seconds)) {
  for (const p of presses) {
    if (!p.down && emu.seconds() >= p.at) { for (const c of keyCodes(p.code, true)) emu.key(c); p.down = true; }
    if (!p.up && emu.seconds() >= p.at + 0.05) { for (const c of keyCodes(p.code, false)) emu.key(c); p.up = true; }
  }
  steps += emu.runMs(16);
}
const ms = Number(process.hrtime.bigint() - t0) / 1e6;
const { width, height, data } = emu.picture();
let lit = 0;
for (let i = 0; i < data.length; i += 4) if (data[i] | data[i + 1] | data[i + 2]) lit++;
console.log(`${emu.seconds().toFixed(1)} s emulated in ${(ms / 1000).toFixed(1)} s (${(Number(seconds) * 1000 / ms).toFixed(2)} times real time); ${(steps / ms / 1e3).toFixed(1)} M instructions a second; ${emu.frames()} frames; the picture ${width} by ${height}, ${lit} dots lit; ${emu.stats.compiled} runs compiled, ${emu.stats.refused} refused`);
if (out && out !== '-') {
  const head = Buffer.from(`P6 ${width} ${height} 255\n`);
  const rgb = Buffer.alloc(width * height * 3);
  for (let i = 0, o = 0; i < data.length; i += 4) { rgb[o++] = data[i]; rgb[o++] = data[i + 1]; rgb[o++] = data[i + 2]; }
  writeFileSync(out, Buffer.concat([head, rgb]));
}
