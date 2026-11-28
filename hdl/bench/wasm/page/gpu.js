// The picture made by the graphics processor (SPEC 12.4): the display's
// kernel, `vga.kernel.wgsl` (generated from the VGA's description by
// `machine shader --kernel Vga.scanline`), run as a fragment shader over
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
  let c = kernel_at(u32(p.y), u32(p.x));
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
  context.configure({ device, format, alphaMode: 'opaque', usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_DST });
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
  // (The picture kept from log to log, and the state its last lines were made with.)
  let kept = null;
  let state = null;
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
    /**
     * A log of the kernel's invocations (the module's `kernel_lines`: the
     * picture's width and height, then the log's words), made in order:
     * a block of memory as it stood goes to the graphics processor before
     * the lines invoked after it; lines that follow one another with the
     * same state are made together. The picture is kept from log to log
     * (a line not invoked keeps what it showed), and shown unless `show`
     * is false. The milliseconds it took here.
     */
    replay({ width, height, words }, show = true) {
      const began = performance.now();
      if (width === 0 || height === 0) return 0;
      if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
      if (!kept || kept.width !== width || kept.height !== height) {
        if (kept) kept.destroy();
        kept = device.createTexture({ size: [width, height], format, usage: GPUTextureUsage.RENDER_ATTACHMENT | GPUTextureUsage.COPY_SRC });
      }
      size = [width, height];
      let run = null;
      const flush = () => {
        if (!run || !group) { run = null; return; }
        const [a, b] = [run[0], Math.min(run[1], height - 1)];
        run = null;
        if (a > b) return;
        const enc = device.createCommandEncoder();
        const p = enc.beginRenderPass({ colorAttachments: [{ view: kept.createView(), loadOp: 'load', storeOp: 'store' }] });
        p.setPipeline(pipeline); p.setBindGroup(0, group); p.setScissorRect(0, a, width, b - a + 1); p.draw(3); p.end();
        device.queue.submit([enc.finish()]);
      };
      for (let i = 2; i < words.length;) {
        const kind = words[i];
        if (kind === 0) {
          // (The memories' lengths: the buffers, and the state's with them.)
          flush();
          const nm = words[i + 1];
          for (const b of buffers) b.destroy();
          buffers = [null];
          for (let k = 0; k < nm; k++) buffers.push(device.createBuffer({ size: words[i + 2 + k] * 4, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST }));
          group = null; state = null;
          i += 2 + nm;
        } else if (kind === 1) {
          flush();
          const [k, at, n] = [words[i + 1], words[i + 2], words[i + 3]];
          device.queue.writeBuffer(buffers[1 + k], at * 4, words.buffer, words.byteOffset + (i + 4) * 4, n * 4);
          i += 4 + n;
        } else if (kind === 3) {
          const ns = words[i + 1];
          const now = words.subarray(i + 2, i + 2 + ns);
          const na = words[i + 2 + ns];
          const line = words[i + 3 + ns];
          if (!state || state.length !== ns || now.some((w, j) => w !== state[j])) {
            flush();
            state = now.slice();
            if (!buffers[0] || buffers[0].size !== (2 + ns) * 4) {
              if (buffers[0]) buffers[0].destroy();
              buffers[0] = device.createBuffer({ size: (2 + ns) * 4, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
              group = null;
            }
            const st = new Uint32Array(2 + ns); st[0] = 720; st[1] = height; st.set(state, 2);
            device.queue.writeBuffer(buffers[0], 0, st);
          }
          if (!group) {
            if (!layout) {
              layout = device.createBindGroupLayout({ entries: buffers.map((_, j) => ({ binding: j === 0 ? 0 : j + 1, visibility: GPUShaderStage.FRAGMENT, buffer: { type: 'read-only-storage' } })) });
              pipeline = pipelineFor(format);
            }
            group = device.createBindGroup({ layout, entries: buffers.map((buffer, j) => ({ binding: j === 0 ? 0 : j + 1, resource: { buffer } })) });
          }
          if (run && line === run[1] + 1) run[1] = line;
          else { flush(); run = [line, line]; }
          i += 3 + ns + na;
        } else if (kind === 4) {
          // (An invocation with the last one's state.)
          const line = words[i + 2];
          if (run && line === run[1] + 1) run[1] = line;
          else { flush(); run = [line, line]; }
          i += 2 + words[i + 1];
        } else {
          said.error = `the log is not understood at word ${i} (${kind})`;
          break;
        }
      }
      flush();
      if (show) {
        const enc = device.createCommandEncoder();
        enc.copyTextureToTexture({ texture: kept }, { texture: context.getCurrentTexture() }, [width, height]);
        device.queue.submit([enc.finish()]);
      }
      return performance.now() - began;
    },
    /** The picture kept from the logs, read back: its dots as RGBA bytes (for a test). */
    async readKept() {
      const [w, h] = size;
      if (!kept) return null;
      const row = Math.ceil(w * 4 / 256) * 256;
      const buffer = device.createBuffer({ size: row * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
      const enc = device.createCommandEncoder();
      enc.copyTextureToBuffer({ texture: kept }, { buffer, bytesPerRow: row }, [w, h]);
      device.queue.submit([enc.finish()]);
      await buffer.mapAsync(GPUMapMode.READ);
      const got = new Uint8Array(buffer.getMappedRange());
      const data = new Uint8Array(w * h * 4);
      const swap = format.startsWith('bgra');
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        const s = y * row + x * 4, d = (y * w + x) * 4;
        data[d] = got[s + (swap ? 2 : 0)]; data[d + 1] = got[s + 1]; data[d + 2] = got[s + (swap ? 0 : 2)]; data[d + 3] = 255;
      }
      buffer.unmap(); buffer.destroy();
      return { width: w, height: h, data };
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
