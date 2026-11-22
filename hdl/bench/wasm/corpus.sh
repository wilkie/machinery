# usage: corpus.sh PROFILE... : each corpus stretch (corpus/*.corpus, the states `machine conform --corpus`
# derived under target/work/conform/corpus) run by the native program and by the module under Node
# (bench/wasm/build.sh PROFILE made both): the instructions made, the time, the saved state and what was
# observed must be the same. The native program is what the corpus contracts are checked on.
H=$(cd "$(dirname "$0")/../.." && pwd); W=$H/target/wasm; C=$H/target/work/conform/corpus
# (Node reserves more address space for a module's memory than a limit of 8 GB allows: run this from a
# shell without one, or with `ulimit -v 16000000`.)
ulimit -v 16000000 2>/dev/null || true
if ! node -e 'new WebAssembly.Memory({initial: 1})' 2>/dev/null; then echo "node cannot make a WebAssembly memory here (an address space limit?)"; exit 2; fi
fail=0
for pr in "$@"; do
  same=0; differ=0
  for m in $H/corpus/*.corpus; do
    name=$(basename $m .corpus)
    med() { f=$(grep "^media $1 " $m | awk '{print $3}'); [ -n "$f" ] && echo "$H/corpus/$f" || echo "-"; }
    steps=$(grep "^stretch PLAY_STEPS" $m | awk '{print $3}')
    for st in $(grep "^state " $m | awk '{print $2}'); do
      a=$($W/at386-$pr $(med PC_BIOS) $(med PC_VGABIOS) $(med PLAY_DISK) $(med PLAY_HD) $steps $C/$name/$st.bin 2>&1 | head -1)
      b=$(node $H/bench/wasm/run.mjs $W/at386-$pr.wasm $(med PC_BIOS) $(med PC_VGABIOS) $(med PLAY_DISK) $(med PLAY_HD) $steps $C/$name/$st.bin 2>/dev/null | head -1)
      if [ -n "$a" ] && [ "$a" = "$b" ]; then same=$((same+1)); else differ=$((differ+1)); echo "$pr $name $st: native [$a] node [$b]"; fi
    done
  done
  echo "$pr: $same stretches the same natively and under Node, $differ not"
  [ $differ -ne 0 ] && fail=1
done
exit $fail
