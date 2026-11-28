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
let owed = 0;
let longest = 0;
let between = 0;
let secondsWas = 0;

function tick() {
  const now = performance.now();
  // The emulated time owed: what has passed, less what was run. A turn
  // runs a whole number of instructions, so it runs a little over, and
  // that is owed back (asked for a millisecond at a time, a console
  // would otherwise run at twice its speed). After a stop (the
  // translator at work, the browser busy) what was missed is made up
  // over the next turns, so the sound is not left short of it; but not
  // more than a quarter of a second of it: a host that cannot keep up
  // runs slow, it does not fall further behind.
  between = Math.max(between, now - last);
  owed = Math.min(owed + (now - last), 250);
  last = now;
  const ms = Math.min(owed, 50);
  const before = emu.seconds();
  // (The last frame completed in the slice is the one shown.)
  let done = null;
  if (ms > 0) {
    steps += emu.runMs(ms, ({ width, height, data }) => {
      if (width > 0) done = { type: 'frame', width, height, data: data.slice() };
    });
  }
  owed -= (emu.seconds() - before) * 1000;
  if (done) postMessage(done);
  if (listening) {
    const sound = emu.audio();
    if (sound) postMessage({ type: 'audio', ...sound }, [sound.data.buffer]);
  }
  // (The longest a turn took, and how much emulated time the second made.)
  longest = Math.max(longest, performance.now() - now);
  if (now - since >= 1000) {
    postMessage({ type: 'status', mips: steps / (now - since) / 1e3, seconds: emu.seconds(), longest, between, speed: (emu.seconds() - secondsWas) / ((now - since) / 1000), ...emu.stats });
    longest = 0;
    between = 0;
    secondsWas = emu.seconds();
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
