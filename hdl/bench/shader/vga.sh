# usage: vga.sh : the VGA's display as a kernel (SPEC 12.4). `Vga.scanline`, the colour of a dot,
# is written as a compute shader; the PC is run to a few screens (text, 16 colours, 256 colours);
# at each the frame is made by the Rust (the same fn, for every dot) and by the shader from the same
# state and memory, and the two compared dot for dot. CHROME: a Chromium with WebGPU.
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); W=$H/target/shader/vga; P=$H/targets/pc; I=$H/targets/i386
F="$P/isabus.machine $P/crtc.machine $P/pc.machine $P/vga.machine $P/sb.machine $P/opl.machine $H/targets/i286/alu.machine $I/i386.machine $I/timing.machine $I/board.machine"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
mkdir -p $W/scenes $W/run/src $W/run/tests
$H/target/release/machine shader --kernel Vga.scanline --check machine_at386_vga --out $W/scenes $F
cp $W/scenes/kernel_inputs.rs $W/run/src/; mv $W/scenes/kernel_inputs.rs $W/run/tests/
$H/target/release/machine build --system At386Vga --profile ${PROFILE:-emulate} --out $W/gen $F | tail -1
cat > $W/run/Cargo.toml <<TOML
[package]
name = "at386_run"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
path = "src/lib.rs"

[dependencies]
machine_at386_vga = { path = "../gen" }

[features]
jit = []
bulk = []
cache = []
kernel = []

[workspace]
TOML
cp $I/at386_wasm.rs $W/run/src/lib.rs
cp $H/bench/shader/vga_frames.rs $W/run/tests/
rm -f $W/scenes/*.bin $W/scenes/*.log
# (The build and the run under a cap on their memory; not the browser, which reserves far more than it uses.)
(ulimit -v 12000000; cd $W/run && MEDIA=$H/../media/built SCENES=$W/scenes cargo test -q --release --features kernel --test vga_frames -- --nocapture 2>&1 | grep -E "^error|^SCENE|FAILED|panicked" -A6 | head -30) || true
ls $W/scenes/*.bin > /dev/null
node $H/bench/shader/vga.mjs $W/scenes
node $H/bench/shader/vga_present.mjs $W/scenes
