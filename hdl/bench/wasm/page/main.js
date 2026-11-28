// The page: fetches the module, the ROMs and the disk (serve.sh puts them
// beside it), starts the worker, draws the frames it posts and sends it
// the keys.
const $ = (id) => document.getElementById(id);
const screen = $('screen');
const ctx = screen.getContext('2d');
const status = $('status');
// (A browser keeps a worker's script longer than a page's: each load of
// the page asks for its scripts afresh.)
const VERSION = Date.now();
let worker = null;
// The picture made by the graphics processor (gpu.js), when asked for:
// its own canvas (a canvas has one kind of context for good).
const gpuScreen = $('gpuscreen');
let presenter = null;
let presenting = false;
let drawMs = 0;
let drawn = 0;
let logs = [];
let waiting = false;
async function present(on) {
  if (on && !presenter) {
    try {
      presenter = await (await import(`./gpu.js?v=${VERSION}`)).createPresenter(gpuScreen, `vga.kernel.wgsl?v=${VERSION}`);
    } catch (e) {
      status.textContent = `Not drawn by the graphics processor: ${e.message || e}`;
      $('gpu').checked = false;
      on = false;
    }
  }
  window.__presenter = presenter;
  presenting = on && !!presenter;
  gpuScreen.hidden = !presenting;
  screen.hidden = presenting;
  logs = [];
  if (worker) worker.postMessage({ type: 'gpu', on: presenting });
  if (presenting) gpuScreen.focus();
}
// Sound: made when the box is ticked (a browser lets a page make sound
// only after its user has done something on it).
let audio = null;
let speaker = null;
// (What the sound's player last said of itself, and the longest wait for a picture.)
let heard = null;
let frameAt = 0;
let frameGap = 0;
async function listen(on) {
  if (on && !audio) {
    audio = new AudioContext();
    await audio.audioWorklet.addModule(`audio.js?v=${VERSION}`);
    speaker = new AudioWorkletNode(audio, 'machine', { outputChannelCount: [2] });
    speaker.connect(audio.destination);
    speaker.port.onmessage = ({ data }) => { heard = data; };
  }
  if (audio) await (on ? audio.resume() : audio.suspend());
  if (worker) worker.postMessage({ type: 'listen', on });
}

const bytes = async (url) => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
};

$('start').onclick = async () => {
  if (worker) worker.terminate();
  status.textContent = 'Loading…';
  try {
    const console_ = CONSOLES[$('clock').value];
    let module, bios, vga, image, hd;
    if (console_) {
      // (A console: one module, and a cartridge where the PC's disk goes.)
      const file = $('romfile').files[0];
      const named = $('rom').value;
      if (!named && !file) throw new Error('Choose a cartridge file.');
      [module, image] = await Promise.all([
        bytes(console_.module),
        named ? bytes(`media/${named}`) : file.arrayBuffer().then((b) => new Uint8Array(b)),
      ]);
      bios = vga = hd = new Uint8Array(0);
    } else {
      const disk = $('disk').value;
      [module, bios, vga, image, hd] = await Promise.all([
        bytes($('clock').value === '486' ? `at486-${$('profile').value}.wasm` : `at386-${$('profile').value}${$('clock').value}.wasm`),
        bytes('media/BIOS-bochs-legacy-at'),
        bytes('media/VGABIOS-lgpl-latest'),
        bytes(`media/${disk}.img`),
        disk === 'omf' ? bytes('media/omf_hd.img') : Promise.resolve(new Uint8Array(0)),
      ]);
    }
    worker = new Worker(`worker.js?v=${VERSION}`, { type: 'module' });
    worker.onmessage = ({ data }) => {
      if (data.type === 'frame') {
        const t = performance.now();
        if (frameAt) frameGap = Math.max(frameGap, t - frameAt);
        frameAt = t;
        if (screen.width !== data.width || screen.height !== data.height) {
          screen.width = data.width;
          screen.height = data.height;
        }
        ctx.putImageData(new ImageData(data.data, data.width, data.height), 0, 0);
      } else if (data.type === 'kernel') {
        // (Every frame's log, in order: each holds what memory became
        // since the last. Made when the browser next shows a picture. If
        // they are not being taken (the page is hidden), the worker is
        // asked to start the log over.)
        logs.push(data);
        if (logs.length > 120) {
          logs = [];
          worker.postMessage({ type: 'gpu', on: true });
        }
        if (!waiting && presenter && presenting) {
          waiting = true;
          requestAnimationFrame(() => {
            waiting = false;
            if (!(presenter && presenting)) return;
            const took = logs;
            logs = [];
            took.forEach((l, k) => { drawMs += presenter.replay(l, k + 1 === took.length); });
            if (took.length) drawn++;
          });
        }
      } else if (data.type === 'audio') {
        if (speaker) speaker.port.postMessage(data, [data.data.buffer]);
      } else if (data.type === 'status') {
        status.textContent = `${data.mips.toFixed(1)} M instructions a second; ${data.seconds.toFixed(0)} s emulated; ${data.compiled} runs compiled` + (data.refused ? `, ${data.refused} refused` : '')
          + `. Speed ${data.speed.toFixed(2)}; longest turn ${data.longest.toFixed(0)} ms, between turns ${data.between.toFixed(0)} ms; longest wait for a picture ${frameGap.toFixed(0)} ms`
          + (heard ? `; sound in hand ${heard.least.toFixed(0)} to ${heard.most.toFixed(0)} ms (aim ${heard.want.toFixed(0)}), silent ${heard.dry.toFixed(0)} ms` : '');
        status.textContent += `. The machine and its picture take ${(data.busy * 100).toFixed(0)}% of the worker's time; drawn by ${data.kernel ? `the graphics processor${presenter && presenter.info ? ` (${presenter.info})` : ''}, ${drawn ? (drawMs / drawn).toFixed(2) : '-'} ms a frame to hand over` : 'the machine'}`;
        // (A module built before it had a kernel to hand over: the machine draws.)
        if (presenting && !data.kernel) {
          $('gpu').checked = false;
          present(false);
          status.textContent += '. This module has no kernel for the graphics processor (it was built before there was one): the machine draws';
        }
        if (presenter && presenter.said.error) status.textContent += `. The graphics processor refused: ${presenter.said.error}`;
        window.__stats = { ...data, frameGap, heard, drawMs: drawn ? drawMs / drawn : 0, refused: presenter ? presenter.said.error : null };
        drawMs = 0; drawn = 0;
        frameGap = 0;
      } else if (data.type === 'error') {
        status.textContent = data.message;
      }
    };
    worker.postMessage({ type: 'start', module, media: { bios, vga, disk: image, hd } });
    await listen($('sound').checked);
    await present($('gpu').checked && !console_);
    (presenting ? gpuScreen : screen).focus();
  } catch (e) {
    status.textContent = String(e);
  }
};

for (const [name, down] of [['keydown', true], ['keyup', false]]) for (const target of [screen, gpuScreen]) {
  target.addEventListener(name, (e) => {
    if (!worker || (down && e.repeat)) return;
    e.preventDefault();
    worker.postMessage({ type: 'key', code: e.code, down });
  });
}

// A console has a cartridge, not a module and a disk: its module, and
// the free test cartridges serve.sh puts beside the page.
const CONSOLES = {
  gb: { module: 'gb-emulate.wasm', roms: [['dmg-acid2.gb', 'dmg-acid2 (test picture)'], ['cpu_instrs.gb', "Blargg's CPU tests"]] },
  nes: { module: 'nes-reference.wasm', roms: [['full_palette.nes', 'full palette (a timed demo)'], ['nestest.nes', 'nestest'], ['scroll.nes', 'scrolling test']] },
  // (The European machine: 50 frames a second, which the cartridges sold there were written to.)
  nespal: { module: 'nespal-reference.wasm', roms: [['nestest.nes', 'nestest'], ['scroll.nes', 'scrolling test']] },
};
function choose(machineChanged) {
  const c = CONSOLES[$('clock').value];
  if (c && machineChanged) {
    $('rom').replaceChildren(...c.roms.map(([v, t]) => new Option(t, v)), new Option('a file of your own…', ''));
  }
  $('romlabel').hidden = !c;
  $('keys').hidden = !c;
  $('profile').parentElement.hidden = !!c;
  $('disk').parentElement.hidden = !!c;
  $('romfile').hidden = !c || $('rom').value !== '';
}
$('clock').onchange = () => choose(true);
$('rom').onchange = () => choose(false);
choose(true);
$('sound').onchange = () => listen($('sound').checked);
$('gpu').onchange = () => present($('gpu').checked && !CONSOLES[$('clock').value]);
