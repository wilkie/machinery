#!/bin/sh
# Builds the oracle against angrylion's rasteriser, fetched (once, by hand:
#   git clone --depth 1 https://github.com/ata4/angrylion-rdp-plus media/cache/angrylion/src)
# beside the test ROMs. Nothing of it is in this repository.
set -e
here=$(cd "$(dirname "$0")" && pwd)
core="$here/../../../../media/cache/angrylion/src/src/core"
out="${1:-$here/../../../target/work/n64/angrylion_oracle}"
[ -f "$core/n64video.c" ] || { echo "no rasteriser at $core" >&2; exit 1; }
[ -f "$core/version.h" ] || printf '#define GIT_BRANCH "local"\n#define GIT_TAG "local"\n#define GIT_COMMIT_HASH "local"\n#define GIT_COMMIT_DATE "local"\n' > "$core/version.h"
gcc -O2 -w -I "$core" -o "$out" "$here/angrylion_oracle.c" "$core/n64video.c" -lm
echo "built $out"
