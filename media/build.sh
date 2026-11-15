#!/bin/sh
# Builds all the media here from what fetch.sh fetched: the free ROMs and
# the games' disks, into media/built (or MEDIA_OUT). The same bytes on
# every build (SHA256SUMS; `sh build.sh --check` compares).
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/env.sh"
for s in build_bios.sh build_lemm.sh build_jetpack.sh build_omf.sh; do sh "$HERE/$s"; done
if [ "$1" = --check ]; then
  (cd "$OUT" && sha256sum -c "$HERE/SHA256SUMS")
fi
