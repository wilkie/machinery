// The picture made by the graphics processor (SPEC 12.4): the display's
// kernel, `vga.kernel.wgsl` (generated from the VGA's description by
// `machine shader --kernel Vga.dot_colour`), run as a fragment shader over
// a canvas. Each frame the worker hands over what the kernel reads (some
// words of state, the video memory's planes, the DAC's colours); the dots
// are the description's function of them, made here and not by the
// machine.
//
// What is written by hand below is only the presenting: a triangle over
// the canvas, and a colour word (6 bits a gun) as the canvas's colour.
const PRESENT = `
@vertex fn present_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  return vec4f(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}
@fragment fn present_fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
  let c = fn_dot_colour(u32(p.y), u32(p.x));
  let rgb = vec3u((c >> 16u) & 63u, (c >> 8u) & 63u, c & 63u);
  return vec4f(vec3f((rgb << vec3u(2u)) | (rgb >> vec3u(4u))) / 255.0, 1.0);
}`;

export async function createPresenter(canvas, kernelUrl) {
  if (!navigator.gpu) throw new Error('this browser has no WebGPU');
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) throw new Error('no graphics adapter for WebGPU');
  const device = await adapter.requestDevice();
  const r = await fetch(kernelUrl);
  if (!r.ok) throw new Error(`${kernelUrl}: ${r.status}`);
  const module = device.createShaderModule({ code: (await r.text()) + PRESENT });
  const errors = (await module.getCompilationInfo()).messages.filter((m) => m.type === 'error');
  if (errors.length) throw new Error(`the kernel does not compile: ${errors[0].lineNum}: ${errors[0].message}`);
  const context = canvas.getContext('webgpu');
  const format = navigator.gpu.getPreferredCanvasFormat();
  context.configure({ device, format, alphaMode: 'opaque' });
  // (The bindings: the state's words at 0, the memories from 2; made
  // when the first frame says how many memories there are.)
  let layout = null;
  let pipeline = null;
  let reading = null;
  const pipelineFor = (target) => device.createRenderPipeline({
    layout: device.createPipelineLayout({ bindGroupLayouts: [layout] }),
    vertex: { module, entryPoint: 'present_vs' },
    fragment: { module, entryPoint: 'present_fs', targets: [{ format: target }] },
    primitive: { topology: 'triangle-list' },
  });
  let buffers = [];
  let group = null;
  let size = [0, 0];
  // (What the graphics processor refused, if anything: shown with the status.)
  const said = { error: null };
  device.addEventListener('uncapturederror', (e) => { said.error = e.error.message; });
  device.lost.then((l) => { said.error = `the device was lost (${l.reason || 'no reason given'}): ${l.message}`; });
  const pass = (enc, view, with_) => {
    const p = enc.beginRenderPass({ colorAttachments: [{ view, loadOp: 'clear', storeOp: 'store' }] });
    p.setPipeline(with_); p.setBindGroup(0, group); p.draw(3); p.end();
  };
  const info = adapter.info ? `${adapter.info.vendor} ${adapter.info.architecture}`.trim() : '';
  return {
    info,
    said,
    /** A frame from the kernel's inputs (`emu.kernel()`'s words), shown on the canvas; the milliseconds it took here. */
    draw(frame) {
      const began = performance.now();
      if (!this.load(frame)) return 0;
      const enc = device.createCommandEncoder();
      pass(enc, context.getCurrentTexture().createView(), pipeline);
      device.queue.submit([enc.finish()]);
      return performance.now() - began;
    },
    /** The kernel's inputs handed to the graphics processor (not yet a picture). */
    load({ width, height, words }) {
      if (width === 0 || height === 0) return false;
      if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
      // (The words: width, height, how many of state, how many memories;
      // the state; each memory's length and words. The shader's `st` is
      // the width and height, then the state; the memories its bindings
      // from 2.)
      const [, , ns, nm] = words;
      const parts = [new Uint32Array(2 + ns)];
      parts[0][0] = 720; parts[0][1] = height; parts[0].set(words.subarray(4, 4 + ns), 2);
      let at = 4 + ns;
      for (let k = 0; k < nm; k++) { const n = words[at++]; parts.push(words.subarray(at, at + n)); at += n; }
      if (!layout) {
        layout = device.createBindGroupLayout({ entries: parts.map((_, i) => ({ binding: i === 0 ? 0 : i + 1, visibility: GPUShaderStage.FRAGMENT, buffer: { type: 'read-only-storage' } })) });
        pipeline = pipelineFor(format);
      }
      if (buffers.length !== parts.length || buffers.some((b, i) => b.size !== parts[i].byteLength)) {
        for (const b of buffers) b.destroy();
        buffers = parts.map((p) => device.createBuffer({ size: p.byteLength, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST }));
        group = device.createBindGroup({ layout, entries: buffers.map((buffer, i) => ({ binding: i === 0 ? 0 : i + 1, resource: { buffer } })) });
      }
      size = [width, height];
      parts.forEach((p, i) => device.queue.writeBuffer(buffers[i], 0, p.buffer, p.byteOffset, p.byteLength));
      return true;
    },
    /** The last frame made again into a texture and read back: its dots as RGBA bytes (for a test). */
    async read() {
      const [w, h] = size;
      if (!group || w === 0) return null;
      reading ??= pipelineFor('rgba8unorm');
      const texture = device.createTexture({ size: [w, h], format: 'rgba8unorm', usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
      const row = Math.ceil(w * 4 / 256) * 256;
      const buffer = device.createBuffer({ size: row * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
      const enc = device.createCommandEncoder();
      pass(enc, texture.createView(), reading);
      enc.copyTextureToBuffer({ texture }, { buffer, bytesPerRow: row }, [w, h]);
      device.queue.submit([enc.finish()]);
      await buffer.mapAsync(GPUMapMode.READ);
      const got = new Uint8Array(buffer.getMappedRange());
      const data = new Uint8Array(w * h * 4);
      for (let y = 0; y < h; y++) data.set(got.subarray(y * row, y * row + w * 4), y * w * 4);
      buffer.unmap(); texture.destroy(); buffer.destroy();
      return { width: w, height: h, data };
    },
  };
}
