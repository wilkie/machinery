// usage: vga_present.mjs DIR : the page's presenter (bench/wasm/page/gpu.js: the kernel as a fragment
// shader over a canvas) given each scene DIR holds (by vga.sh), the picture it makes read back and
// compared, dot for dot, with the frame the Rust made.
import { copyFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inBrowser } from './browser.mjs';

const dir = process.argv[2];
copyFileSync(join(dirname(fileURLToPath(import.meta.url)), '../wasm/page/gpu.js'), join(dir, 'gpu.js'));
const script = `
async function main({ scenes, logs }) {
  const canvas = document.createElement('canvas');
  document.body.appendChild(canvas);
  const { createPresenter } = await import('/f/gpu.js');
  const presenter = await createPresenter(canvas, '/f/kernel.wgsl');
  const out = [];
  for (const name of scenes) {
    const v = new Uint32Array(await (await fetch('/f/' + name)).arrayBuffer());
    const [w, h, ns, nm] = v;
    let at = 4 + ns;
    for (let k = 0; k < nm; k++) at += 1 + v[at];
    // (Handed over and made into a texture: a headless browser's software adapter does not show a canvas.)
    const ms = 0; presenter.load({ width: w, height: h, words: v.subarray(0, at) });
    const got = await presenter.read();
    if (!got) { out.push({ name, error: presenter.said.error || 'nothing read back' }); continue; }
    const expected = v.subarray(at, at + w * h);
    let differ = 0, first = null;
    for (let i = 0; i < w * h; i++) {
      const c = expected[i], e = [(c >> 16) & 63, (c >> 8) & 63, c & 63].map((x) => (x << 2) | (x >> 4));
      if (got.data[i * 4] !== e[0] || got.data[i * 4 + 1] !== e[1] || got.data[i * 4 + 2] !== e[2]) { differ++; first ??= 'line ' + Math.floor(i / w) + ' dot ' + (i % w) + ': ' + e + ' against ' + Array.from(got.data.subarray(i * 4, i * 4 + 3)); }
    }
    out.push({ name, w, h, differ, first, ms, error: presenter.said.error });
  }
  // The lines by the log: two frames' invocations made in order, each with the memory of its
  // moment; the picture kept against the machine's own drawing of the last frame.
  for (const name of logs) {
    const v = new Uint32Array(await (await fetch('/f/' + name)).arrayBuffer());
    const [w, h, n] = v;
    const words = new Uint32Array(2 + n); words[0] = w; words[1] = h; words.set(v.subarray(3, 3 + n), 2);
    presenter.replay({ width: w, height: h, words }, false);
    const got = await presenter.readKept();
    if (!got) { out.push({ name, error: presenter.said.error || 'nothing read back' }); continue; }
    const drawn = v.subarray(3 + n);
    let differ = 0, first = null;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      const c = drawn[y * 720 + x], e = [(c >> 16) & 63, (c >> 8) & 63, c & 63].map((q) => (q << 2) | (q >> 4)), i = (y * w + x) * 4;
      if (got.data[i] !== e[0] || got.data[i + 1] !== e[1] || got.data[i + 2] !== e[2]) { differ++; first ??= 'line ' + y + ' dot ' + x + ': ' + e + ' against ' + Array.from(got.data.subarray(i, i + 3)); }
    }
    out.push({ name, w, h, differ, first, log: true, error: presenter.said.error });
  }
  return out;
}`;
const scenes = readdirSync(dir).filter((f) => f.endsWith('.bin')).sort();
const logs = readdirSync(dir).filter((f) => f.endsWith('.log')).sort();
let bad = 0;
for (const s of await inBrowser(script, { scenes, logs }, dir)) {
  console.log(`${s.name.replace(/\.(bin|log)$/, '')}: ${s.error ? 'the graphics processor: ' + s.error : s.differ === 0 ? (s.log ? `the lines made from the log are the machine's own drawing, every dot of ${s.w} by ${s.h}` : `the presenter's picture is the Rust's frame, every dot of ${s.w} by ${s.h}`) : `${s.log ? 'from the log, ' : ''}${s.differ} dots differ; the first: ${s.first}`}`);
  bad += s.error ? 1 : s.differ;
}
process.exit(bad ? 1 : 0);
