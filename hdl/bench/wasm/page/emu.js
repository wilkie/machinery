// The 386 AT module (bench/wasm/build.sh) as an object a host drives: a
// page's worker (worker.js) or Node (smoke.mjs). The JIT core's host side
// is here: a run's bytes made a module, linked to the emulator's memory
// and table, its function put in the table (machine-jit, wasm_engine.rs).
// That is done synchronously, which a worker and Node allow and a page's
// main thread does not.

export async function createEmulator(moduleBytes, { bios, vga, disk, hd }) {
  let x;
  const installed = [];
  const free = [];
  // (What the translator has cost: modules made, those refused, the
  // times all were thrown away, the bytes and milliseconds of making.)
  const stats = { compiled: 0, refused: 0, cleared: 0, bytes: 0, ms: 0 };
  const env = {
    machine_jit_install(ptr, len) {
      const began = performance.now();
      try {
        const bytes = new Uint8Array(x.memory.buffer, ptr, len).slice();
        stats.bytes += len;
        const imports = { env: { memory: x.memory, table: x.__indirect_function_table } };
        const run = new WebAssembly.Instance(new WebAssembly.Module(bytes), imports).exports.run;
        let i = free.pop();
        if (i === undefined) i = x.__indirect_function_table.grow(1);
        x.__indirect_function_table.set(i, run);
        installed.push(i);
        stats.compiled++;
        stats.ms += performance.now() - began;
        return i;
      } catch (e) {
        stats.refused++;
        return 0;
      }
    },
    machine_jit_clear() {
      stats.cleared++;
      for (const i of installed) {
        x.__indirect_function_table.set(i, null);
        free.push(i);
      }
      installed.length = 0;
    },
  };
  x = (await WebAssembly.instantiate(moduleBytes, { env })).instance.exports;
  const put = (bytes) => {
    if (!bytes || bytes.length === 0) return [0, 0];
    const p = x.at_alloc(bytes.length);
    new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
    return [p, bytes.length];
  };
  x.at_new(...put(bios), ...put(vga), ...put(disk), ...put(hd));
  x.at_draw(1);
  // (Until someone listens, the FM chip's samples are not made.)
  x.at_listen(0);

  let rgba = new Uint8ClampedArray(0);
  return {
    stats,
    /**
     * So much emulated time more (at most so many instructions), `frame`
     * called with the picture each time the VGA completes one: the picture
     * is drawn a line at a time as the beam goes, and is whole only then.
     * The instructions made.
     */
    runMs(ms, frame, steps = 50_000_000) {
      const until = x.at_seconds() + ms / 1000;
      let made = 0;
      for (;;) {
        const left = (until - x.at_seconds()) * 1000;
        if (left <= 0 || made >= steps) break;
        const before = x.at_frames();
        const n = Number(x.at_run_ms(left, BigInt(steps - made)));
        made += n;
        if (x.at_frames() !== before && frame) frame(this.present === 'kernel' ? this.kernel() : this.picture());
        else if (n === 0) break;
      }
      return made;
    },
    /** Whether anyone hears the machine (its sound is not made otherwise). */
    listen(on) {
      x.at_listen(on ? 1 : 0);
      if (on && x.at_audio_take) x.at_audio_take();
    },
    /**
     * The sound made since last asked: its rate, its channels and the
     * samples (interleaved, -1 to 1), or null where the module makes none.
     */
    audio() {
      if (!x.at_audio_take) return null;
      const frames = x.at_audio_take();
      if (frames === 0) return null;
      const channels = x.at_audio_channels();
      const data = new Float32Array(x.memory.buffer, x.at_audio(), frames * channels).slice();
      return { rate: x.at_audio_rate(), channels, data };
    },
    seconds: () => x.at_seconds(),
    /** Frames the VGA has drawn. */
    frames: () => x.at_frames(),
    /** A key's set-1 code (bit 7: released; 0xE0 before an extended key's). */
    key: (code) => x.at_key(code),
    /**
     * How a completed frame is handed over: 'picture' (its dots, drawn by
     * the machine a line at a time), or 'kernel' (the log of the display's
     * kernel's invocations since the last frame, each line's with the
     * memory of its moment, for the host's graphics processor to make the
     * dots: the machine then draws none itself). 'kernel' only where the
     * module has one. Asked for again, the log starts over.
     */
    present: 'picture',
    hasKernel: () => !!x.at_kernel_lines,
    presentBy(how) {
      this.present = how === 'kernel' && x.at_kernel_lines ? 'kernel' : 'picture';
      if (x.at_kernel_lines) x.at_kernel_lines(this.present === 'kernel' ? 1 : 0);
      x.at_draw(this.present === 'kernel' ? 0 : 1);
    },
    /** The kernel's log since last taken: the picture's size, and the words (the module's `kernel_lines`). */
    kernel() {
      const n = x.at_kernel_log_take();
      const words = new Uint32Array(x.memory.buffer, x.at_kernel(), n).slice();
      return { kernel: true, width: words[0], height: words[1], words };
    },
    /** The picture as RGBA bytes, with its width and height in dots. */
    picture() {
      const [w, h] = [x.at_frame_width(), x.at_frame_height()];
      if (w === 0 || h === 0) return { width: 0, height: 0, data: rgba.subarray(0, 0) };
      if (rgba.length !== w * h * 4) rgba = new Uint8ClampedArray(w * h * 4);
      // (The memory's buffer is another after it grows: taken each time.)
      // (The address first: asking may grow the memory, and the buffer
      // is another after that.)
      const at = x.at_frame();
      const dots = new Uint32Array(x.memory.buffer, at, 720 * h);
      let o = 0;
      for (let y = 0; y < h; y++) {
        let i = y * 720;
        for (let c = 0; c < w; c++) {
          const d = dots[i++];
          const r = (d >> 16) & 63, g = (d >> 8) & 63, b = d & 63;
          rgba[o++] = (r << 2) | (r >> 4);
          rgba[o++] = (g << 2) | (g >> 4);
          rgba[o++] = (b << 2) | (b >> 4);
          rgba[o++] = 255;
        }
      }
      return { width: w, height: h, data: rgba };
    },
  };
}

// A keyboard event's `code` as set-1 codes: the make code, and whether
// 0xE0 goes before it.
export const KEYS = {
  Escape: [0x01], Digit1: [0x02], Digit2: [0x03], Digit3: [0x04], Digit4: [0x05], Digit5: [0x06], Digit6: [0x07],
  Digit7: [0x08], Digit8: [0x09], Digit9: [0x0a], Digit0: [0x0b], Minus: [0x0c], Equal: [0x0d], Backspace: [0x0e],
  Tab: [0x0f], KeyQ: [0x10], KeyW: [0x11], KeyE: [0x12], KeyR: [0x13], KeyT: [0x14], KeyY: [0x15], KeyU: [0x16],
  KeyI: [0x17], KeyO: [0x18], KeyP: [0x19], BracketLeft: [0x1a], BracketRight: [0x1b], Enter: [0x1c],
  ControlLeft: [0x1d], KeyA: [0x1e], KeyS: [0x1f], KeyD: [0x20], KeyF: [0x21], KeyG: [0x22], KeyH: [0x23],
  KeyJ: [0x24], KeyK: [0x25], KeyL: [0x26], Semicolon: [0x27], Quote: [0x28], Backquote: [0x29], ShiftLeft: [0x2a],
  Backslash: [0x2b], KeyZ: [0x2c], KeyX: [0x2d], KeyC: [0x2e], KeyV: [0x2f], KeyB: [0x30], KeyN: [0x31],
  KeyM: [0x32], Comma: [0x33], Period: [0x34], Slash: [0x35], ShiftRight: [0x36], AltLeft: [0x38], Space: [0x39],
  CapsLock: [0x3a], F1: [0x3b], F2: [0x3c], F3: [0x3d], F4: [0x3e], F5: [0x3f], F6: [0x40], F7: [0x41], F8: [0x42],
  F9: [0x43], F10: [0x44], F11: [0x57], F12: [0x58],
  ControlRight: [0x1d, true], AltRight: [0x38, true], Home: [0x47, true], ArrowUp: [0x48, true],
  PageUp: [0x49, true], ArrowLeft: [0x4b, true], ArrowRight: [0x4d, true], End: [0x4f, true],
  ArrowDown: [0x50, true], PageDown: [0x51, true], Insert: [0x52, true], Delete: [0x53, true],
};

/** The codes to send for a key going down or up. */
export function keyCodes(code, down) {
  const k = KEYS[code];
  if (!k) return [];
  const c = down ? k[0] : k[0] | 0x80;
  return k[1] ? [0xe0, c] : [c];
}
