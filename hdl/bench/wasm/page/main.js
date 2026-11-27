// The page: fetches the module, the ROMs and the disk (serve.sh puts them
// beside it), starts the worker, draws the frames it posts and sends it
// the keys.
const $ = (id) => document.getElementById(id);
const screen = $('screen');
const ctx = screen.getContext('2d');
const status = $('status');
let worker = null;

const bytes = async (url) => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return new Uint8Array(await r.arrayBuffer());
};

$('start').onclick = async () => {
  if (worker) worker.terminate();
  status.textContent = 'Loading…';
  try {
    const disk = $('disk').value;
    const [module, bios, vga, image, hd] = await Promise.all([
      bytes($('clock').value === '486' ? `at486-${$('profile').value}.wasm` : `at386-${$('profile').value}${$('clock').value}.wasm`),
      bytes('media/BIOS-bochs-legacy-at'),
      bytes('media/VGABIOS-lgpl-latest'),
      bytes(`media/${disk}.img`),
      disk === 'omf' ? bytes('media/omf_hd.img') : Promise.resolve(new Uint8Array(0)),
    ]);
    worker = new Worker('worker.js', { type: 'module' });
    worker.onmessage = ({ data }) => {
      if (data.type === 'frame') {
        if (screen.width !== data.width || screen.height !== data.height) {
          screen.width = data.width;
          screen.height = data.height;
        }
        ctx.putImageData(new ImageData(data.data, data.width, data.height), 0, 0);
      } else if (data.type === 'status') {
        status.textContent = `${data.mips.toFixed(1)} M instructions a second; ${data.seconds.toFixed(0)} s emulated; ${data.compiled} runs compiled` + (data.refused ? `, ${data.refused} refused` : '');
      } else if (data.type === 'error') {
        status.textContent = data.message;
      }
    };
    worker.postMessage({ type: 'start', module, media: { bios, vga, disk: image, hd } });
    screen.focus();
  } catch (e) {
    status.textContent = String(e);
  }
};

for (const [name, down] of [['keydown', true], ['keyup', false]]) {
  screen.addEventListener(name, (e) => {
    if (!worker || (down && e.repeat)) return;
    e.preventDefault();
    worker.postMessage({ type: 'key', code: e.code, down });
  });
}
