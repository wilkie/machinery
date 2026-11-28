# usage: build.sh PROFILE [MHZ]: the 386 AT of that profile as a WebAssembly module (target/wasm/at386-PROFILE.wasm)
# and as a native program that does the same (target/wasm/at386-PROFILE), from targets/i386/at386_wasm.rs.
# MHZ: the same machine with its processor's clock that many MHz and not 25 (no machine there was: a 386
# overclocked, its bus's clock kept near 8.33 MHz by the divider), as at386-PROFILE-MHZ.
# MHZ "486": the 486 AT (At486Vga, targets/i486), as at486-PROFILE.
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); pr=$1; mhz=$2; W=$H/target/wasm; P=$H/targets/pc; I=$H/targets/i386
ulimit -v 8000000; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
tag=$pr; board=$I/board.machine; sys=At386Vga; crate=machine_at386_vga; cpu=I386; out=at386; more=""
if [ "$mhz" = 486 ]; then
  mhz=""; tag=$pr-486; sys=At486Vga; crate=machine_at486_vga; cpu=I486DX; out=at486
  X=$H/targets/x87
  more="$H/targets/i486/i486.machine $X/fp80.machine $X/fp80_consts.machine $X/fp80_trans.machine $H/targets/i486/i486dx.machine $H/targets/i486/timing.machine $H/targets/i486/at486.machine"
fi
mkdir -p $W
if [ -n "$mhz" ]; then
  tag=$pr-$mhz; board=$W/board-$mhz.machine
  python3 - $I/board.machine $board $mhz <<'CLOCK'
import sys
src, out, mhz = sys.argv[1], sys.argv[2], int(sys.argv[3])
s = open(src).read()
i = s.index('system At386Vga {'); j = s.index('clock rtc_clk', i)
b = s[i:j]
assert b.count('clock cpu_clk: 25 MHz;') == 1 and b.count('clock bclk = cpu_clk / 3;') == 1
b = b.replace('clock cpu_clk: 25 MHz;', 'clock cpu_clk: %d MHz;' % mhz).replace('clock bclk = cpu_clk / 3;', 'clock bclk = cpu_clk / %d;' % max(1, round(mhz * 3 / 25)))
open(out, 'w').write(s[:i] + b + s[j:])
CLOCK
fi
$H/target/release/machine build --system $sys --profile $pr --out $W/gen-$tag $P/isabus.machine $P/crtc.machine $P/pc.machine $P/vga.machine $P/sb.machine $P/opl.machine $H/targets/i286/alu.machine $I/i386.machine $I/timing.machine $board $more | tail -1
mkdir -p $W/run-$tag/src
cat > $W/run-$tag/Cargo.toml <<TOML
[package]
name = "at386_run"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
path = "src/lib.rs"
crate-type = ["cdylib", "rlib"]

[[bin]]
name = "at386_run"
path = "src/main.rs"

[dependencies]
$crate = { path = "../gen-$tag" }

[features]
# (The profile has the JIT core: its counts, its threshold; and its bulk
# repeats: `place` shows their notes.)
jit = []
bulk = []
cache = []
kernel = []

[profile.release]
debug = 1
lto = "fat"
codegen-units = 1

[workspace]
TOML
sed "s/machine_at386_vga::I386/$crate::$cpu/g; s/machine_at386_vga/$crate/g" $I/at386_wasm.rs > $W/run-$tag/src/lib.rs
# (The display as a kernel, SPEC 12.4: the shader beside the module for a host's graphics processor,
# and what it reads handed over by the module.)
$H/target/release/machine shader --kernel Vga.dot_colour --check $crate --out $W/run-$tag/kernel $P/isabus.machine $P/crtc.machine $P/pc.machine $P/vga.machine $P/sb.machine $P/opl.machine $H/targets/i286/alu.machine $I/i386.machine $I/timing.machine $board $more | tail -1
cp $W/run-$tag/kernel/kernel_inputs.rs $W/run-$tag/src/; cp $W/run-$tag/kernel/kernel.wgsl $W/vga.kernel.wgsl
cat > $W/run-$tag/src/main.rs <<'RS'
//! at386_run BIOS VGABIOS DISK HD|- STEPS [STATE]: as `run.mjs` does with the
//! module (STATE: from that saved state, what is observed recorded).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let read = |p: &str| if p == "-" { Vec::new() } else { std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}")) };
    let mut sys = at386_run::machine(&read(&a[1]), &read(&a[2]), &read(&a[3]), &read(&a[4]));
    // (`AT386_HOT`: the entries before a run is compiled, as `run.mjs` says it.)
    if let Some(h) = std::env::var("AT386_HOT").ok().and_then(|v| v.parse().ok()) {
        at386_run::set_hot(h);
    }
    if let Some(state) = a.get(6) {
        assert!(at386_run::resume(&mut sys, &read(state)), "the saved state loads");
    }
    // (`AT386_KEYS`: STEP:CODE,... keys pressed at those steps; `AT386_EVERY`: the
    // dispatcher's counts and the host's time each so many steps.)
    if let Ok(keys) = std::env::var("AT386_KEYS") {
        let every: u64 = std::env::var("AT386_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000_000);
        let total: u64 = a[5].parse().expect("steps");
        let mut keys: Vec<(u64, u8)> = keys.split(',').flat_map(|k| {
            let (at, code) = k.split_once(':').expect("STEP:CODE");
            let (at, code) = (at.parse::<u64>().unwrap(), u8::from_str_radix(code, 16).unwrap());
            [(at, code), (at + 3_000_000, code | 0x80)]
        }).collect();
        keys.sort();
        let (mut made, mut k, mut was, mut t, mut emu) = (0u64, 0, sys.trace_counts(), std::time::Instant::now(), sys.now() as u64);
        while made < total {
            let next = keys.get(k).map_or(u64::MAX, |x| x.0).min((made / every + 1) * every).min(total);
            made += at386_run::run(&mut sys, next - made).max(1);
            while k < keys.len() && keys[k].0 <= made { at386_run::key(&mut sys, keys[k].1); k += 1; }
            if made % every == 0 {
                let c = sys.trace_counts();
                let d: Vec<u64> = c.iter().zip(was.iter()).map(|(a, b)| a - b).collect();
                let now = sys.now() as u64;
                println!("at {:>5} M: host {:>5} ms, machine time {:>12}, counts {:?}", made / 1_000_000, t.elapsed().as_millis(), now - emu, d);
                was = c; t = std::time::Instant::now(); emu = now;
            }
        }
        println!("{}", sys.trace_report(40));
        return;
    }
    let made = at386_run::run(&mut sys, a[5].parse().expect("steps"));
    // (The state first, then what was observed, as `run.mjs` asks for them:
    // gathering the observations is itself something the state holds.)
    let (now, state) = (sys.now() as u64, at386_run::state_hash(&mut sys));
    let seen = if a.len() > 6 { format!(" observed {:016x}", at386_run::observed(&mut sys)) } else { String::new() };
    println!("instructions {made} now {now} state {state:016x}{seen}");
    // (`AT386_CACHE`: the 486's cache's counts: reads it answered, lines filled, reads with it off.)
    #[cfg(feature = "cache")]
    if std::env::var_os("AT386_CACHE").is_some() {
        let c = &sys.board().cpu;
        println!("cache hits {} fills {} off {}", c.cache_hits, c.cache_fills, c.cache_off);
    }
    // (`AT386_SAVE`: the saved state written there, as `run.mjs` writes it.)
    if let Some(path) = std::env::var_os("AT386_SAVE") {
        std::fs::write(path, sys.save_state()).expect("AT386_SAVE");
    }
    // (`AT386_PLACE`: where the processor is, as `run.mjs` prints it.)
    if std::env::var_os("AT386_PLACE").is_some() {
        println!("{}", at386_run::place(&mut sys));
    }
}
RS
cd $W/run-$tag
# (The module's table of functions exported and growable: a compiled run's
# function is put in it by the host, `run.mjs`.)
feat=""; grep -q "pub fn jit_set_hot" $W/gen-$tag/src/lib.rs && feat="--features jit"
grep -q "pub jit_bulk_mark" $W/gen-$tag/src/lib.rs && feat="--features jit,bulk"
grep -q "pub cache_hits" $W/gen-$tag/src/lib.rs && feat="${feat:---features} ${feat:+,}cache" && feat=$(echo "$feat" | sed 's/ ,/,/')
feat="${feat:---features} ${feat:+,}kernel"; feat=$(echo "$feat" | sed 's/ ,/,/')
RUSTFLAGS="-C link-arg=--export-table -C link-arg=--growable-table" CARGO_TARGET_DIR=$W/tgt-$tag cargo build -q --release --lib --target wasm32-unknown-unknown $feat
CARGO_TARGET_DIR=$W/tgt-$tag cargo build -q --release --bin at386_run $feat
[ $out = at486 ] && tag=$pr
cp $W/tgt-${tag%-486}${more:+-486}/wasm32-unknown-unknown/release/at386_run.wasm $W/$out-$tag.wasm
cp $W/tgt-${tag%-486}${more:+-486}/release/at386_run $W/$out-$tag
ls -la $W/$out-$tag.wasm $W/$out-$tag | awk '{print $5, $9}'
