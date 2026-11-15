# Sourced by the scripts here: where what they fetch and build goes.
# MEDIA_CACHE: what fetch.sh downloads (default media/cache);
# MEDIA_OUT: what the build scripts make (default media/built).
# Neither is in the repository (.gitignore). LC_ALL=C: files go onto a
# disk in the same order everywhere.
MEDIA_CACHE=${MEDIA_CACHE:-$HERE/cache}
MEDIA_OUT=${MEDIA_OUT:-$HERE/built}
ROMS=$MEDIA_CACHE
OUT=$MEDIA_OUT
LC_ALL=C
export LC_ALL
