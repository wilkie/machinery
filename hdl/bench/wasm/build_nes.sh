# usage: build_nes.sh [PROFILE] [pal]: the NES (targets/nes) of that profile (emulate) as a WebAssembly
# module, target/wasm/nes-PROFILE.wasm (`pal`: the PAL NES, nespal-PROFILE.wasm), from targets/nes/nes_wasm.rs: for the page (bench/wasm/page).
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); pr=${1:-reference}; W=$H/target/wasm; sys=Nes; crate=machine_nes; n=nes
if [ "$2" = pal ]; then sys=NesPal; crate=machine_nes_pal; n=nespal; export NES_PAL=1; fi
G=$H/targets/nes
ulimit -v 8000000; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
mkdir -p $W/run-$n-$pr/src
$H/target/release/machine build --system $sys --profile $pr --out $W/gen-$n-$pr $G/n6502.machine $G/timing.machine $G/nesbus.machine $G/ppu.machine $G/nes.machine | tail -1
cat > $W/run-$n-$pr/Cargo.toml <<TOML
[package]
name = "nes_run"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
path = "src/lib.rs"
crate-type = ["cdylib", "rlib"]

[dependencies]
machine_nes = { package = "$crate", path = "../gen-$n-$pr" }

[profile.release]
lto = "fat"
codegen-units = 1

[workspace]
TOML
cp $G/nes_wasm.rs $W/run-$n-$pr/src/lib.rs
cd $W/run-$n-$pr
RUSTFLAGS="-C link-arg=--export-table -C link-arg=--growable-table" CARGO_TARGET_DIR=$W/tgt-$n-$pr cargo build -q --release --lib --target wasm32-unknown-unknown
cp $W/tgt-$n-$pr/wasm32-unknown-unknown/release/nes_run.wasm $W/$n-$pr.wasm
ls -la $W/$n-$pr.wasm | awk '{print $5, $9}'
