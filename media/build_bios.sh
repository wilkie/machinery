#!/bin/sh
# Builds the free ROMs the 386 AT can boot instead of AMI's and IBM's, into
# media/built (or MEDIA_OUT), from the Bochs project's 2.7 release
# (fetch.sh fetches it; not in the repository):
# - BIOS-bochs-legacy-at: its "legacy" system BIOS (LGPL; for ISA
#   machines, without PCI), patched (patches/rombios-2.7-at.patch) for a
#   real AT where it relied on Bochs's hardware: it seeks before reading,
#   writing or formatting a diskette (a real 765 does them where its head
#   is; Bochs's own controller moved it), and it gates A20 through the
#   keyboard controller (an AT has no port 92h, the PS/2's fast gate),
#   closing it before it boots, as an AT's POST does. Built as the release builds it, with its date fixed
#   (unpatched, this makes Ubuntu's bochsbios byte for byte, and the
#   release's binary but for the weekday in a version string).
# - VGABIOS-lgpl-latest: the LGPL VGABIOS 0.8a, as the release ships it.
# Use them with the AT tests' PC_BIOS and PC_VGABIOS. Needs bcc and as86
# (Ubuntu: bcc, bin86), gcc and perl.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/env.sh"
mkdir -p "$OUT"
TAR="$ROMS/bochs/bochs-2.7.tar.gz"
[ -f "$TAR" ] || { echo "no $TAR: run fetch.sh" >&2; exit 1; }
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
tar -xzf "$TAR" -C "$TMP" bochs-2.7/bios
cd "$TMP/bochs-2.7"
patch -p1 < "$HERE/patches/rombios-2.7-at.patch"
# (configure would write this; the BIOS takes only the version from it.)
printf '#define VERSION "2.7"\n' > bxversion.h
cd bios
gcc -o biossums biossums.c
gcc '-DBIOS_BUILD_DATE="08/01/21"' -DLEGACY -E -P rombios.c > _rombiosl_.c
bcc -o rombiosl.s -C-c -D__i86__ -0 -S _rombiosl_.c
sed -e 's/^\.text//' -e 's/^\.data//' rombiosl.s > _rombiosl_.s
as86 _rombiosl_.s -b tmpl.bin -u- -w- -g -0 -j -O -l rombiosl.txt
./biossums tmpl.bin
cp tmpl.bin "$OUT/BIOS-bochs-legacy-at"
cp VGABIOS-lgpl-latest "$OUT/VGABIOS-lgpl-latest"
echo "built $OUT/BIOS-bochs-legacy-at and $OUT/VGABIOS-lgpl-latest"
