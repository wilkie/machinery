// usage: vga.mjs DIR : DIR's kernel.wgsl run over each scene DIR holds (NAME.bin, by vga_frames.rs),
// in a headless Chromium's WebGPU: the frame the shader makes compared, dot for dot, with the frame
// the Rust made by the same description; and, for what it tells, with the frame the machine drew.
import { readdirSync } from 'node:fs';
import { inBrowser } from './browser.mjs';

const dir = process.argv[2];
const script = `
async function main({ scenes }) {
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) throw new Error('no WebGPU adapter');
  const device = await adapter.requestDevice();
  const code = await (await fetch('/f/kernel.wgsl')).text();
  const module = device.createShaderModule({ code });
  const errors = (await module.getCompilationInfo()).messages.filter((m) => m.type === 'error').map((m) => m.lineNum + ':' + m.linePos + ' ' + m.message);
  if (errors.length) return { errors };
  device.pushErrorScope('validation');
  const pipeline = await device.createComputePipelineAsync({ layout: 'auto', compute: { module, entryPoint: 'kernel' } });
  const out = [];
  for (const name of scenes) {
    const v = new Uint32Array(await (await fetch('/f/' + name)).arrayBuffer());
    const [w, h, ns, nm] = v;
    let at = 4;
    const st = new Uint32Array(2 + ns); st[0] = w; st[1] = h; st.set(v.subarray(at, at + ns), 2); at += ns;
    const buffer = (data) => { const b = device.createBuffer({ size: Math.max(4, data.byteLength), usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST }); device.queue.writeBuffer(b, 0, data); return b; };
    const entries = [{ binding: 0, resource: { buffer: buffer(st) } }];
    for (let k = 0; k < nm; k++) { const n = v[at++]; entries.push({ binding: 2 + k, resource: { buffer: buffer(v.slice(at, at + n)) } }); at += n; }
    const size = w * h * 4;
    const outp = device.createBuffer({ size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC });
    const read = device.createBuffer({ size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
    entries.push({ binding: 1, resource: { buffer: outp } });
    const group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries });
    const t0 = performance.now();
    const enc = device.createCommandEncoder();
    const pass = enc.beginComputePass();
    pass.setPipeline(pipeline); pass.setBindGroup(0, group); pass.dispatchWorkgroups(Math.ceil(w / 8), Math.ceil(h / 8)); pass.end();
    enc.copyBufferToBuffer(outp, 0, read, 0, size);
    device.queue.submit([enc.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const ms = performance.now() - t0;
    const got = new Uint32Array(read.getMappedRange());
    const expected = v.subarray(at, at + w * h), drawn = v.subarray(at + w * h, at + 2 * w * h);
    let differ = 0, first = null, fromDrawn = 0, lit = 0;
    const colours = new Set();
    for (let i = 0; i < w * h; i++) {
      if (got[i] !== expected[i]) { differ++; first ??= 'line ' + Math.floor(i / w) + ' dot ' + (i % w) + ': Rust ' + expected[i].toString(16) + ', WGSL ' + got[i].toString(16); }
      if (expected[i] !== drawn[i]) fromDrawn++;
      if (expected[i]) lit++;
      colours.add(expected[i]);
    }
    out.push({ name, w, h, differ, first, fromDrawn, lit, colours: colours.size, ms });
  }
  const failed = await device.popErrorScope();
  return { out, validation: failed ? failed.message : null };
}`;
const scenes = readdirSync(dir).filter((f) => f.endsWith('.bin')).sort();
const got = await inBrowser(script, { scenes }, dir);
if (got.errors) { console.log('the shader does not compile:\n  ' + got.errors.slice(0, 12).join('\n  ')); process.exit(1); }
if (got.validation) { console.log('the shader is refused: ' + got.validation); process.exit(1); }
let bad = 0;
for (const s of got.out) {
  console.log(`${s.name.replace('.bin', '')}: ${s.w} by ${s.h}, ${s.lit} dots lit in ${s.colours} colours; ${s.differ === 0 ? 'the shader\'s frame is the Rust\'s, every dot' : s.differ + ' dots differ; the first: ' + s.first} (${s.ms.toFixed(0)} ms on the software adapter); the frame the machine drew a line at a time differs in ${s.fromDrawn}`);
  bad += s.differ;
}
process.exit(bad ? 1 : 0);
