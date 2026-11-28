// A page's script run in a headless Chromium with WebGPU, over its debugging port:
//   browser.mjs SCRIPT.js [ARG.json]  ->  what the script's `main(arg)` answers, as JSON.
// CHROME: the browser's path. The adapter is the software one (SwiftShader): no GPU is needed.
import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync, mkdtempSync, existsSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// (`files`: a directory or an options object: { files, url (a page to open in place of the empty
// one), screenshot (where to write the page's picture, as a PNG, when the script is done) }.)
export async function inBrowser(script, arg, options) {
  const { files, url, screenshot } = typeof options === 'string' ? { files: options } : options ?? {};
  const chrome = process.env.CHROME;
  if (!chrome) throw new Error('CHROME: the path of a Chromium with WebGPU');
  // (WebGPU wants a secure context: a page from this host is one.)
  // (`files`: a directory whose files the page may fetch, as /f/NAME.)
  const server = createServer((req, res) => {
    const name = req.url.startsWith('/f/') ? decodeURIComponent(req.url.slice(3)) : null;
    if (name && files && !name.includes('/') && existsSync(join(files, name))) { res.writeHead(200, { 'content-type': name.endsWith('.js') ? 'text/javascript' : 'application/octet-stream' }); res.end(readFileSync(join(files, name))); return; }
    res.writeHead(name ? 404 : 200, { 'content-type': 'text/html' }); res.end('<!doctype html><title>shader</title>');
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const port = 9400 + Math.floor(Math.random() * 400);
  const dir = mkdtempSync(join(tmpdir(), 'machine-shader-'));
  const p = spawn(chrome, ['--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${dir}`, '--no-first-run', ...(process.env.CHROME_FLAGS ?? '--enable-unsafe-webgpu --ignore-gpu-blocklist --enable-features=Vulkan --use-angle=swiftshader-webgl --use-webgpu-adapter=swiftshader --no-sandbox').split(' '), 'about:blank'], { stdio: 'ignore' });
  try {
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    let target = null, last = null;
    for (let i = 0; i < 80 && !target; i++) { await sleep(150); try { target = (await (await fetch(`http://127.0.0.1:${port}/json`, { signal: AbortSignal.timeout(800) })).json()).find((t) => t.type === 'page'); } catch (e) { last = e; } }
    if (!target) throw new Error('the browser did not start: ' + last);
    const note = (m) => { if (process.env.SHADER_TRACE) console.error(m); };
    note('page found');
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((r) => { ws.onopen = r; });
    let id = 0; const waiting = new Map();
    ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id && waiting.has(m.id)) { waiting.get(m.id)(m); waiting.delete(m.id); } };
    const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); ws.send(JSON.stringify({ id, method, params })); });
    note('socket open');
    await send('Page.enable');
    await send('Page.navigate', { url: url ?? `http://127.0.0.1:${server.address().port}/` });
    await sleep(500);
    note('page loaded');
    const expression = `(async () => { ${script}\n return JSON.stringify(await main(${JSON.stringify(arg ?? null)})); })()`;
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description || r.result.exceptionDetails.text);
    if (screenshot) writeFileSync(screenshot, Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).result.data, 'base64'));
    return JSON.parse(r.result.result.value);
  } finally {
    p.kill();
    server.close();
  }
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const [script, arg] = process.argv.slice(2);
  console.log(JSON.stringify(await inBrowser(readFileSync(script, 'utf8'), arg ? JSON.parse(readFileSync(arg, 'utf8')) : null)));
  process.exit(0);
}
