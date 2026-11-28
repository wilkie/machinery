// usage: page.mjs PROFILE MACHINE DISK SECONDS OUT.png [gpu|machine] : the page (bench/wasm/page, served on
// 8386) run in a headless Chromium with the picture made by the graphics processor (or by the
// machine), for so many seconds: what it says of itself each second, and its picture at the end.
import { inBrowser } from './browser.mjs';

const [profile, machine, disk, seconds, shot, how = 'gpu'] = process.argv.slice(2);
const script = `
async function main({ profile, machine, disk, seconds, gpu }) {
  const problems = [];
  window.addEventListener('error', (e) => problems.push(String(e.message)));
  window.addEventListener('unhandledrejection', (e) => problems.push(String(e.reason)));
  await new Promise((r) => setTimeout(r, 1500));
  const set = (i, v) => { const e = document.getElementById(i); e.value = v; e.dispatchEvent(new Event('change')); };
  set('clock', machine); set('profile', profile); set('disk', disk);
  document.getElementById('sound').checked = false;
  document.getElementById('gpu').checked = gpu;
  document.getElementById('start').click();
  const rows = [];
  for (let t = 0; t < seconds; t++) {
    await new Promise((r) => setTimeout(r, 1000));
    // (Enter every six seconds, into whichever canvas shows: past a game's opening screens.)
    if (t % 6 === 5) for (const type of ['keydown', 'keyup']) document.getElementById(gpu ? 'gpuscreen' : 'screen').dispatchEvent(new KeyboardEvent(type, { code: 'Enter', bubbles: true }));
    if (window.__stats) rows.push({ busy: window.__stats.busy, kernel: window.__stats.kernel, speed: window.__stats.speed, mips: window.__stats.mips, drawMs: window.__stats.drawMs });
  }
  // (The picture's colours, read back as the browser has them.)
  const shown = document.getElementById(gpu ? 'gpuscreen' : 'screen');
  const count = (d, width, height) => {
    const colours = new Map(); let lit = 0;
    for (let i = 0; i < d.length; i += 4) { const k = (d[i] << 16) | (d[i + 1] << 8) | d[i + 2]; colours.set(k, (colours.get(k) || 0) + 1); if (k) lit++; }
    return { width, height, lit, colours: colours.size, most: [...colours.entries()].sort((a, b) => b[1] - a[1]).slice(0, 4).map(([k, n]) => k.toString(16) + ':' + n) };
  };
  let seen;
  if (gpu) {
    const r = await Promise.race([window.__presenter.readKept().catch((e) => { problems.push(String(e)); return null; }), new Promise((d) => setTimeout(() => d(null), 8000))]);
    if (window.__presenter.said.error) problems.push(window.__presenter.said.error);
    seen = r ? count(r.data, r.width, r.height) : { width: 0, height: 0, lit: 0, colours: 0, most: ['not read back'] };
  } else {
    const x = shown.getContext('2d');
    seen = count(x.getImageData(0, 0, shown.width, shown.height).data, shown.width, shown.height);
  }
  return { rows, problems, seen, status: document.getElementById('status').textContent };
}`;
const got = await inBrowser(script, { profile, machine, disk, seconds: Number(seconds), gpu: how === 'gpu' }, { url: 'http://127.0.0.1:8386/', screenshot: shot });
const tail = got.rows.slice(Math.floor(got.rows.length / 2));
const mean = (k) => tail.reduce((s, r) => s + r[k], 0) / Math.max(1, tail.length);
console.log(`${how}: second half of ${seconds} s: the worker busy ${(mean('busy') * 100).toFixed(0)}% of the time, speed ${mean('speed').toFixed(2)}, ${mean('mips').toFixed(1)} M instructions a second${how === 'gpu' ? `, ${mean('drawMs').toFixed(2)} ms a frame to hand over; by the kernel: ${tail.every((r) => r.kernel)}` : ''}`);
console.log(`the picture: ${got.seen.width} by ${got.seen.height}, ${got.seen.lit} dots lit in ${got.seen.colours} colours (the commonest: ${got.seen.most.join(', ')})`);
console.log(got.status);
if (got.problems.length) console.log('problems: ' + got.problems.join('; '));
