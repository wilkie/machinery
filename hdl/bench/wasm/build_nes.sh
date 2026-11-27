# usage: build_nes.sh [PROFILE]: the NES (targets/nes) of that profile (emulate) as a WebAssembly
# module, target/wasm/nes-PROFILE.wasm, from targets/nes/nes_wasm.rs: for the page (bench/wasm/page).
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); pr=${1:-reference}; W=$H/target/wasm; G=$H/targets/nes
ulimit -v 8000000; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
mkdir -p $W/run-nes-$pr/src
$H/target/release/machine build --system Nes --profile $pr --out $W/gen-nes-$pr $G/n6502.machine $G/timing.machine $G/nesbus.machine $G/ppu.machine $G/nes.machine | tail -1
cat > $W/run-nes-$pr/Cargo.toml <<TOML
[package]
name = "nes_run"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
path = "src/lib.rs"
crate-type = ["cdylib", "rlib"]

[dependencies]
machine_nes = { path = "../gen-nes-$pr" }

[profile.release]
lto = "fat"
codegen-units = 1

[workspace]
TOML
cp $G/nes_wasm.rs $W/run-nes-$pr/src/lib.rs
cd $W/run-nes-$pr
RUSTFLAGS="-C link-arg=--export-table -C link-arg=--growable-table" CARGO_TARGET_DIR=$W/tgt-nes-$pr cargo build -q --release --lib --target wasm32-unknown-unknown
cp $W/tgt-nes-$pr/wasm32-unknown-unknown/release/nes_run.wasm $W/nes-$pr.wasm
ls -la $W/nes-$pr.wasm | awk '{print $5, $9}'
