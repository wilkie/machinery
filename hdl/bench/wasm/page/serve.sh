# usage: serve.sh [PORT]: the page on http://localhost:PORT (8386), from a directory of links to the
# page's files, the modules bench/wasm/build.sh made (target/wasm/at386-*.wasm) and the media
# (../media/built: the free ROMs and the disks media/build.sh makes).
H=$(cd "$(dirname "$0")/../../.." && pwd); port=${1:-8386}; d=$H/target/wasm/page
rm -rf $d; mkdir -p $d/media
for f in index.html main.js worker.js emu.js audio.js gpu.js; do ln -s $H/bench/wasm/page/$f $d/$f; done
for f in $H/target/wasm/at386-*.wasm $H/target/wasm/at486-*.wasm $H/target/wasm/gb-*.wasm $H/target/wasm/nes-*.wasm $H/target/wasm/nespal-*.wasm $H/target/wasm/vga.kernel.wgsl; do [ -e "$f" ] && ln -s $f $d/; done
for f in BIOS-bochs-legacy-at VGABIOS-lgpl-latest lemm.img jetpack.img omf.img omf_hd.img; do
  [ -e $H/../media/built/$f ] && ln -s $H/../media/built/$f $d/media/$f
done
# (The consoles' free test ROMs, where they have been fetched: media/cache.)
for f in dmg-acid2/dmg-acid2.gb gb-test-roms/cpu_instrs/cpu_instrs.gb nes-test-roms/full_palette/full_palette.nes nes-test-roms/other/nestest.nes nes-test-roms/scrolltest/scroll.nes; do
  [ -e $H/../media/cache/$f ] && ln -s $H/../media/cache/$f $d/media/$(basename $f)
done
ls $d $d/media
echo "http://localhost:$port/"
# (Nothing is to be kept by the browser: the scripts and modules here change.)
cd $d && exec python3 -c "
import http.server, sys
class H(http.server.SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header('Cache-Control', 'no-store')
        super().end_headers()
http.server.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[1])), H).serve_forever()
" $port
