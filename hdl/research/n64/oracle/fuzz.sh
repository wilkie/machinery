#!/bin/sh
# The display processor against the oracle on lists made at random.
#     sh research/n64/oracle/fuzz.sh FIRST-SEED COUNT [CASES]
# Each seed is so many lists (20 by default), run on the board one after
# another and then by the oracle; the first list of a seed that leaves
# memory otherwise is named, and its trace kept (target/work/n64/trace).
cd "$(dirname "$0")/../../.." || exit 1
hdl=$(pwd); t=$hdl/target/work/n64/trace; mkdir -p "$t"
first=${1:-1}; count=${2:-5}; cases=${3:-20}; same=0; other=0
seed=$first
while [ "$seed" -lt $((first + count)) ]; do
    (ulimit -v 8000000; export RUST_TEST_THREADS=1 CARGO_BUILD_JOBS=4; cd target/work/n64/sys && FUZZ_OUT="$t" FUZZ_SEED=$seed FUZZ_CASES=$cases timeout 1200 cargo test --release --test n64 fuzz -- --nocapture > "$hdl/target/logs/n64-fuzz.log" 2>&1) || { echo "seed $seed: the board's run failed:"; grep -E "panicked|^error" -A3 "$hdl/target/logs/n64-fuzz.log" | head -8; }
    f="$t/fuzz$seed.dptrace"
    if [ -f "$f" ]; then
        r=$("$hdl/target/work/n64/angrylion_oracle" "$f" "$t/fuzz$seed.theirs")
        if echo "$r" | grep -qv ": 0 bytes of memory differ$"; then other=$((other + 1)); echo "seed $seed: $(echo "$r" | grep -v ': 0 bytes of memory differ$' | head -1)"; else same=$((same + 1)); rm -f "$f" "$t/fuzz$seed.theirs" "$t/fuzz$seed.lists"; fi
    fi
    seed=$((seed + 1))
done
echo "$same seeds of $cases lists each leave memory as the oracle does; $other do not"
