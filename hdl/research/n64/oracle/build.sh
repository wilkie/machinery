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
# One correction, made in place: the fill colour's byte for an 8-bit picture is
# chosen by the address's low two bits (the shift is by whole bytes; as fetched,
# the expression shifts by bits and then by three, which no picture bears out).
sed -i 's/(wstate->fill_color >> ((fb \& 3) ^ 3) << 3) \& 0xff/(wstate->fill_color >> (((fb \& 3) ^ 3) << 3)) \& 0xff/' "$core/n64video/rdp/fbuffer.c"
# And one choice: its full span loops are always used. It has shortened ones for when the
# combiner uses no texel, or only one, which leave out the texel made a dot (or a line) ahead;
# they part from the full loop where the combiner's first cycle feeds on what the last dot's
# left, across the end of a line. The full loop is the model of the chip.
sed -i 's/switch (wstate->other_modes.f.textureuselevel0)/switch (0)/; s/switch (wstate->other_modes.f.textureuselevel1)/switch (0)/' "$core/n64video/rdp/rasterizer.c"
gcc -O2 -w -I "$core" -o "$out" "$here/angrylion_oracle.c" -lm
echo "built $out"
