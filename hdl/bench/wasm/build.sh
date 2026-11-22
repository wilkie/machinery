# usage: build.sh PROFILE: the 386 AT of that profile as a WebAssembly module (target/wasm/at386-PROFILE.wasm)
# and as a native program that does the same (target/wasm/at386-PROFILE), from targets/i386/at386_wasm.rs.
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); pr=$1; W=$H/target/wasm; P=$H/targets/pc; I=$H/targets/i386
ulimit -v 8000000; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
mkdir -p $W
$H/target/release/machine build --system At386Vga --profile $pr --out $W/gen-$pr $P/isabus.machine $P/crtc.machine $P/pc.machine $P/vga.machine $P/sb.machine $P/opl.machine $H/targets/i286/alu.machine $I/i386.machine $I/timing.machine $I/board.machine | tail -1
mkdir -p $W/run-$pr/src
cat > $W/run-$pr/Cargo.toml <<TOML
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
machine_at386_vga = { path = "../gen-$pr" }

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
cp $I/at386_wasm.rs $W/run-$pr/src/lib.rs
cat > $W/run-$pr/src/main.rs <<'RS'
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
cd $W/run-$pr
# (The module's table of functions exported and growable: a compiled run's
# function is put in it by the host, `run.mjs`.)
feat=""; grep -q "pub fn jit_set_hot" $W/gen-$pr/src/lib.rs && feat="--features jit"
grep -q "pub jit_bulk_mark" $W/gen-$pr/src/lib.rs && feat="--features jit,bulk"
RUSTFLAGS="-C link-arg=--export-table -C link-arg=--growable-table" CARGO_TARGET_DIR=$W/tgt-$pr cargo build -q --release --lib --target wasm32-unknown-unknown $feat
CARGO_TARGET_DIR=$W/tgt-$pr cargo build -q --release --bin at386_run $feat
cp $W/tgt-$pr/wasm32-unknown-unknown/release/at386_run.wasm $W/at386-$pr.wasm
cp $W/tgt-$pr/release/at386_run $W/at386-$pr
ls -la $W/at386-$pr.wasm $W/at386-$pr | awk '{print $5, $9}'
