// usage: check.mjs CHECK.wgsl VECTORS.json : each unit's entry of the checking shader run over the
// arguments the Rust test drew, its results compared with the Rust's (`check.sh`).
import { readFileSync } from 'node:fs';
import { inBrowser } from './browser.mjs';

const [wgsl, vectors] = process.argv.slice(2);
const script = `
async function main({ code, units }) {
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) throw new Error('no WebGPU adapter');
  const device = await adapter.requestDevice();
  device.pushErrorScope('validation');
  const module = device.createShaderModule({ code });
  const info = await module.getCompilationInfo();
  const errors = info.messages.filter((m) => m.type === 'error').map((m) => m.lineNum + ':' + m.linePos + ' ' + m.message);
  if (errors.length) return { errors };
  const results = [];
  for (const u of units) {
    const n = u.inputs.length / u.k;
    const pipeline = await device.createComputePipelineAsync({ layout: 'auto', compute: { module, entryPoint: 'check_' + u.unit } });
    const inp = device.createBuffer({ size: u.inputs.length * 4, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
    device.queue.writeBuffer(inp, 0, new Uint32Array(u.inputs));
    const size = n * u.r * 4;
    const outp = device.createBuffer({ size, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC });
    const read = device.createBuffer({ size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
    const group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: [{ binding: 0, resource: { buffer: inp } }, { binding: 1, resource: { buffer: outp } }] });
    const enc = device.createCommandEncoder();
    const pass = enc.beginComputePass();
    pass.setPipeline(pipeline); pass.setBindGroup(0, group); pass.dispatchWorkgroups(Math.ceil(n / 64)); pass.end();
    enc.copyBufferToBuffer(outp, 0, read, 0, size);
    device.queue.submit([enc.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    results.push({ unit: u.unit, outputs: Array.from(new Uint32Array(read.getMappedRange())) });
  }
  const failed = await device.popErrorScope();
  return { results, validation: failed ? failed.message : null, adapter: (adapter.info && (adapter.info.vendor + ' ' + adapter.info.architecture)) || '' };
}`;
const units = JSON.parse(readFileSync(vectors, 'utf8'));
const got = await inBrowser(script, { code: readFileSync(wgsl, 'utf8'), units });
if (got.errors) { console.log('the shader does not compile:\n  ' + got.errors.slice(0, 12).join('\n  ')); process.exit(1); }
if (got.validation) { console.log('the shader is refused: ' + got.validation); process.exit(1); }
let bad = 0;
for (const u of units) {
  const g = got.results.find((r) => r.unit === u.unit).outputs;
  const n = u.inputs.length / u.k;
  let differ = 0, first = null;
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < u.r; j++) {
      if (g[i * u.r + j] !== u.outputs[i * u.r + j]) { differ++; first ??= `arguments [${u.inputs.slice(i * u.k, (i + 1) * u.k).map((x) => '0x' + x.toString(16)).join(', ')}]: Rust 0x${u.outputs[i * u.r + j].toString(16)}, WGSL 0x${g[i * u.r + j].toString(16)} (word ${j})`; break; }
    }
  }
  console.log(`${u.unit}: ${n} calls${u.skipped ? ` (${u.skipped} more left out: arguments the unit does not take)` : ''}, ${differ === 0 ? 'the WGSL gives what the Rust gives in all' : differ + ' differ; the first: ' + first}`);
  bad += differ;
}
process.exit(bad ? 1 : 0);
