#!/bin/bash
# Build the Linux release wheel inside the pinned quay.io/pypa/manylinux_2_28_<arch> image
# (the release recipe, .github/workflows/rust-release.yml). The same command on a runner or on a
# workstation:
#
#   docker run --rm -e SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)" -e HOST_UID="$(id -u)" \
#     -v "$PWD:/io:ro" -v "$OUT:/out" "$IMAGE" bash /io/tools/native/release/build-manylinux.sh
#
# The checkout is copied to /src, so every path the compilers see is the same on every host
# and the checkout itself is never written (build.rs writes the implementation marker into
# src/pietto). Toolchain: gcc-toolset of the image (DuckDB C++ against the image's glibc 2.28
# and libstdc++), Rust 1.100.0 from rustup-init 1.29.3 checked by sha256, maturin by hash.
set -euo pipefail
: "${SOURCE_DATE_EPOCH:?the commit time of the tree, from the host}"
arch=$(uname -m)
case "$arch" in
    x86_64) rustup_sha256=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55 ;;
    aarch64) rustup_sha256=9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282 ;;
    *) echo "build-manylinux: no pinned rustup-init for $arch" >&2; exit 1 ;;
esac
curl --proto '=https' --tlsv1.2 -sSf -o /tmp/rustup-init \
    "https://static.rust-lang.org/rustup/archive/1.29.3/$arch-unknown-linux-gnu/rustup-init"
echo "$rustup_sha256  /tmp/rustup-init" | sha256sum -c --quiet -
chmod +x /tmp/rustup-init
/tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.100.0 --component clippy,rustfmt
export PATH="$HOME/.cargo/bin:$PATH"

py=/opt/python/cp313-cp313/bin/python  # the abi3 floor; maturin only reads its tag
"$py" -m pip install --quiet --require-hashes --no-deps --only-binary :all: \
    -r /io/ci/maturin-requirements.txt

cp -a /io /src
cd /src
export CARGO_TARGET_DIR=/build/target
maps="$HOME/.cargo=/cargo $HOME/.rustup=/rustup"
RUSTFLAGS="" CFLAGS="" CXXFLAGS=""
for m in $maps; do
    RUSTFLAGS+=" --remap-path-prefix=$m"
    CFLAGS+=" -ffile-prefix-map=$m"
done
export RUSTFLAGS CFLAGS CXXFLAGS="$CFLAGS"
# check, not repair: a wheel that needs a library grafted in fails instead of changing shape.
"$py" -m maturin build --release --locked --compatibility manylinux_2_28 --auditwheel check \
    -i "$py" --out /out
auditwheel show /out/*.whl
chown -R "${HOST_UID:-0}" /out
