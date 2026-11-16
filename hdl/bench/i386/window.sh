# usage: window.sh BIN GAME (lemm, jetpack, omf): over the game's window (the free ROMs, not drawing), host instructions a guest instruction, guest instructions and host instructions an emulated second. BIN: an at386 test binary of the profile (as compare_games.py builds).
H=$(cd "$(dirname "$0")/../.." && pwd); M=${MEDIA_OUT:-$H/../media/built}; bin=$1; g=$2
PERF=$(cd $H/bench/i386 && python3 -c 'import perfbin; print(perfbin.find())'); rm -rf $H/bench/i386/__pycache__
case $g in lemm) img=lemm.img; t1=40; t2=90; x="X=1";; jetpack) img=jetpack.img; t1=60; t2=180; x="X=1";; omf) img=omf.img; t1=160; t2=240; x="PLAY_HD=$M/omf_hd.img PLAY_KEYS=45:1c";; esac
ulimit -v 8000000
for t in $t1 $t2; do
  out=$(env $x PC_BIOS=$M/BIOS-bochs-legacy-at PC_VGABIOS=$M/VGABIOS-lgpl-latest PLAY_DISK=$M/$img PLAY_SECONDS=$t PLAY_EVERY=1000000 PLAY_DRAW=0 timeout 2400 $PERF stat -x, -e instructions:u -o /dev/stdout $bin --ignored --nocapture --exact play_disk 2>&1)
  eval "h_$t=$(echo "$out" | grep instructions:u | cut -d, -f1)"; eval "n_$t=$(echo "$out" | grep -o 'PLAY [a-z]* [a-z]* instructions [0-9]*' | grep -o '[0-9]*$')"
done
python3 -c "
h=$(eval echo \$h_$t2)-$(eval echo \$h_$t1); n=$(eval echo \$n_$t2)-$(eval echo \$n_$t1); s=$t2-$t1
print('%-8s %6.1f host/guest  %5.2f M guest/s  %.3f G host/s' % ('$g', h/n, n/s/1e6, h/s/1e9))"
