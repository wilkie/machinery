#!/bin/sh
# The display processor against the oracle: the board's harness run over
# the tests named (as `KROM_ONLY` takes them; all of the collection's
# with none), its lists traced, and angrylion's rasteriser run over each.
# Needs the board built in target/work/n64/sys and the oracle (build.sh).
#     sh research/n64/oracle/check.sh [names]
cd "$(dirname "$0")/../../.." || exit 1
hdl=$(pwd); t=$hdl/target/work/n64/trace; mkdir -p "$t"; rm -f "$t"/*.dptrace "$t"/*.theirs
(ulimit -v 8000000; export RUST_TEST_THREADS=1 CARGO_BUILD_JOBS=4; cd target/work/n64/sys && KROM_ONLY="$1" KROM_TRACE="$t" timeout 2700 cargo test --release --test n64 krom -- --nocapture > "$hdl/target/logs/n64-trace.log" 2>&1)
same=0; other=0
for f in "$t"/*.dptrace; do
    [ -f "$f" ] || continue
    r=$("$hdl/target/work/n64/angrylion_oracle" "$f" "${f%.dptrace}.theirs")
    if echo "$r" | grep -qv ": 0 bytes"; then other=$((other + 1)); echo "$(basename "$f" .dptrace): $(echo "$r" | grep -v ': 0 bytes' | head -3 | tr '\n' ';')"; else same=$((same + 1)); fi
    rm -f "${f%.dptrace}.theirs"
done
echo "$same tests' lists leave memory as the oracle does in every byte; $other do not"
