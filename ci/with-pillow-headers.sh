#!/usr/bin/env bash
# Ubuntu package jobs build the pinned Pillow source until the fixed wheel ships.
set -euo pipefail
: "${1:?expected a command to run with Pillow build headers}"

check_headers() {
    cc -x c - -ljpeg -lz -o /dev/null <<'EOF'
#include <stdio.h>
#include <jpeglib.h>
#include <zlib.h>
int main(void) { return 0; }
EOF
}

if check_headers 2>/dev/null; then
    exec "$@"
fi

# Use the runner's authenticated package indexes and the exact installed
# runtimes. Do not install packages or change the runtime library search path.
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
arch=$(cc -print-multiarch)
jpeg=$(dpkg-query -W -f='${Version}' libjpeg-turbo8)
zlib=$(dpkg-query -W -f='${Version}' zlib1g)
(
    cd "$work"
    apt-get download "libjpeg-turbo8-dev=$jpeg" "zlib1g-dev=$zlib"
    for deb in ./*.deb; do dpkg-deb -x "$deb" .; done
)
lib="$work/usr/lib/$arch"
ln -sfn "/usr/lib/$arch/libjpeg.so.8" "$lib/libjpeg.so"
ln -sfn "/usr/lib/$arch/libz.so.1" "$lib/libz.so"
export C_INCLUDE_PATH="$work/usr/include:$work/usr/include/$arch${C_INCLUDE_PATH:+:$C_INCLUDE_PATH}"
export LIBRARY_PATH="$lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
check_headers
"$@"
