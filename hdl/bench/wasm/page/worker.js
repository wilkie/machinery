// The emulator in a worker: it runs emulated time as the clock passes,
// posts the picture when the VGA has drawn another frame, and takes keys.
// (Loaded under the page's own version, so that a browser that has kept
// an old copy of one script does not run it beside a new copy of another.
// Not waited for here: a message that came while this script waited
// would be lost. The handlers below wait for it.)
const wrapper = import('./emu.js' + self.location.search);

let emu = null;
let last = 0;
let steps = 0;
let since = 0;
let listening = false;
let over = 0;

function tick() {
  const now = performance.now();
  // As much emulated time as has passed (not more than 50 ms at once: a
  // host that cannot keep up runs slow, it does not fall further behind).
  // What a slice ran beyond what was asked (a machine runs some whole
  // number of instructions, several milliseconds' worth in a console) is
  // taken off the next: asked for a millisecond at a time, it would
  // otherwise run at twice its speed.
  const ms = Math.min(now - last, 50) - over;
  last = now;
  const before = emu.seconds();
  // (The last frame completed in the slice is the one shown.)
  let done = null;
  if (ms > 0) {
    steps += emu.runMs(ms, ({ width, height, data }) => {
      if (width > 0) done = { type: 'frame', width, height, data: data.slice() };
    });
  }
  over = Math.max(0, (emu.seconds() - before) * 1000 - ms);
  if (done) postMessage(done);
  if (listening) {
    const sound = emu.audio();
    if (sound) postMessage({ type: 'audio', ...sound }, [sound.data.buffer]);
  }
  if (now - since >= 1000) {
    postMessage({ type: 'status', mips: steps / (now - since) / 1e3, seconds: emu.seconds(), ...emu.stats });
    steps = 0;
    since = now;
  }
  setTimeout(tick, 0);
}

onmessage = async ({ data }) => {
  if (data.type === 'start') {
    try {
      emu = await (await wrapper).createEmulator(data.module, data.media);
      emu.listen(listening);
      last = since = performance.now();
      postMessage({ type: 'started' });
      tick();
    } catch (e) {
      postMessage({ type: 'error', message: String(e) });
    }
  } else if (data.type === 'listen') {
    listening = data.on;
    if (emu) emu.listen(listening);
  } else if (data.type === 'key' && emu) {
    for (const c of (await wrapper).keyCodes(data.code, data.down)) emu.key(c);
  }
};
