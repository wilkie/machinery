# usage: build_gb.sh [PROFILE]: the Game Boy (targets/gb) of that profile (emulate) as a WebAssembly
# module, target/wasm/gb-PROFILE.wasm, from targets/gb/gb_wasm.rs: for the page (bench/wasm/page).
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); pr=${1:-emulate}; W=$H/target/wasm; G=$H/targets/gb
ulimit -v 8000000; export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
mkdir -p $W/run-gb-$pr/src
$H/target/release/machine build --system GameBoy --profile $pr --out $W/gen-gb-$pr $G/sm83.machine $G/timing.machine $G/gb.machine | tail -1
cat > $W/run-gb-$pr/Cargo.toml <<TOML
[package]
name = "gb_run"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
path = "src/lib.rs"
crate-type = ["cdylib", "rlib"]

[dependencies]
machine_game_boy = { path = "../gen-gb-$pr" }

[profile.release]
lto = "fat"
codegen-units = 1

[workspace]
TOML
cp $G/gb_wasm.rs $W/run-gb-$pr/src/lib.rs
cd $W/run-gb-$pr
RUSTFLAGS="-C link-arg=--export-table -C link-arg=--growable-table" CARGO_TARGET_DIR=$W/tgt-gb-$pr cargo build -q --release --lib --target wasm32-unknown-unknown
cp $W/tgt-gb-$pr/wasm32-unknown-unknown/release/gb_run.wasm $W/gb-$pr.wasm
ls -la $W/gb-$pr.wasm | awk '{print $5, $9}'
