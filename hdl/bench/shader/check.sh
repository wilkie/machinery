# usage: check.sh UNIT[,UNIT...] FILE.machine... : the units as Rust and as WGSL, made over the same
# arguments (their corners, then COUNT at random: 4096), what the two give compared bit for bit.
# The Rust is the generated crate's (the units put in a crate with an isa of nothing, to hold them);
# the WGSL runs in a headless Chromium's WebGPU on its software adapter (CHROME: the browser).
set -e
H=$(cd "$(dirname "$0")/../.." && pwd); units=$1; shift
W=$H/target/shader; mkdir -p $W
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
cat > $W/holder.machine <<'M'
// An isa of nothing, for a crate to hold units alone.
isa Holder {
    space mem: addr u16 -> u8, little_endian;
    register PC: u16;
    fault UD { vector: 0, class: Fault }
    fn code_address() -> u16 { return PC; }
    fn next_byte() -> u8 { let b = mem.read_u8(code_address()); PC = PC + 1; return b; }
    istream { space mem; address code_address; next next_byte; undefined UD; }
    instruction Nop { mnemonic "nop"; encoding { opcode 0x00; } semantics { } }
}
M
$H/target/release/machine shader --unit "$units" --out $W --check machine_holder --count ${COUNT:-4096} "$@"
$H/target/release/machine build --isa Holder --out $W/crate $W/holder.machine "$@" | tail -1
mkdir -p $W/crate/tests && cp $W/shader_vectors.rs $W/crate/tests/
# (The build under a cap on its memory; not the browser, which reserves far more than it uses.)
rm -f $W/vectors.json
(ulimit -v 12000000; cd $W/crate && SHADER_VECTORS=$W/vectors.json cargo test -q --release --test shader_vectors 2>&1 | grep -E "^error|FAILED|panicked" -A6 | head -20) || true
[ -e $W/vectors.json ] || { echo "the Rust test wrote no vectors"; exit 1; }
node $H/bench/shader/check.mjs $W/check.wgsl $W/vectors.json
