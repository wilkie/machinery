# usage: build.sh PROFILE [MHZ]: the 386 AT of that profile as a WebAssembly module (target/wasm/at386-PROFILE.wasm)
# and as a native program that does the same (target/wasm/at386-PROFILE), from targets/i386/at386_wasm.rs.
# MHZ: the same machine with its processor's clock that many MHz and not 25 (no machine there was: a 386
# overclocked, its bus's clock kept near 8.33 MHz by the divider), as at386-PROFILE-MHZ.
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); pr=$1; mhz=$2; W=$H/target/wasm; P=$H/targets/pc; I=$H/targets/i386
ulimit -v 8000000; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
tag=$pr; board=$I/board.machine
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
$H/target/release/machine build --system At386Vga --profile $pr --out $W/gen-$tag $P/isabus.machine $P/crtc.machine $P/pc.machine $P/vga.machine $P/sb.machine $P/opl.machine $H/targets/i286/alu.machine $I/i386.machine $I/timing.machine $board | tail -1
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
machine_at386_vga = { path = "../gen-$tag" }

[features]
# (The profile has the JIT core: its counts, its threshold; and its bulk
# repeats: `place` shows their notes.)
jit = []
bulk = []

[profile.release]
debug = 1
lto = "fat"
codegen-units = 1

[workspace]
TOML
cp $I/at386_wasm.rs $W/run-$tag/src/lib.rs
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
    let made = at386_run::run(&mut sys, a[5].parse().expect("steps"));
    // (The state first, then what was observed, as `run.mjs` asks for them:
    // gathering the observations is itself something the state holds.)
    let (now, state) = (sys.now() as u64, at386_run::state_hash(&mut sys));
    let seen = if a.len() > 6 { format!(" observed {:016x}", at386_run::observed(&mut sys)) } else { String::new() };
    println!("instructions {made} now {now} state {state:016x}{seen}");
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
RUSTFLAGS="-C link-arg=--export-table -C link-arg=--growable-table" CARGO_TARGET_DIR=$W/tgt-$tag cargo build -q --release --lib --target wasm32-unknown-unknown $feat
CARGO_TARGET_DIR=$W/tgt-$tag cargo build -q --release --bin at386_run $feat
cp $W/tgt-$tag/wasm32-unknown-unknown/release/at386_run.wasm $W/at386-$tag.wasm
cp $W/tgt-$tag/release/at386_run $W/at386-$tag
ls -la $W/at386-$tag.wasm $W/at386-$tag | awk '{print $5, $9}'
