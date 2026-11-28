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
async function main({ scenes }) {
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
  return out;
}`;
const scenes = readdirSync(dir).filter((f) => f.endsWith('.bin')).sort();
let bad = 0;
for (const s of await inBrowser(script, { scenes }, dir)) {
  console.log(`${s.name.replace('.bin', '')}: ${s.error ? 'the graphics processor: ' + s.error : s.differ === 0 ? `the presenter's picture is the Rust's frame, every dot of ${s.w} by ${s.h}` : `${s.differ} dots differ; the first: ${s.first}`}`);
  bad += s.error ? 1 : s.differ;
}
process.exit(bad ? 1 : 0);
