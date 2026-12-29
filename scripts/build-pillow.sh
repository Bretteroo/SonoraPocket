#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Cross-builds Pillow for a player's Python and unpacks it into a runtime's
# site directory, for a player whose system no published build loads on (a
# small system lacks the many libraries such a build links). The backend
# uses Pillow to shrink covers to the size the app asks for; without it
# covers come whole, and the player decodes them at full size. This one is
# built with only what the backend needs, JPEG and PNG, with libjpeg-turbo
# and zlib linked in statically. Every source is pinned by its SHA-256.
#
# Usage: build-pillow.sh SITE HOST_PYTHON TARGET_PYTHON_TARBALL CROSS WORK FLAGS PROCESSOR PLATFORM
#   SITE                    where the package goes (the runtime's site/)
#   HOST_PYTHON             this computer's Python, the player's version
#   TARGET_PYTHON_TARBALL   the player's python-build-standalone archive
#   CROSS                   the cross compiler's path and prefix
#   WORK                    a directory for the build, kept between runs
#   FLAGS                   the C compiler's flags for the player's CPU
#   PROCESSOR               the CPU as CMake names it, such as armv7-a
#   PLATFORM                the platform as Python names it, such as
#                           linux-armv7l
#
# Run by a player's device.env (its runtime_extras) from
# scripts/build-release.sh. Needs cmake and make.
set -eu
site=$1 host_python=$2 target_python=$3 cross=$4 work=$5 cpu_flags=$6 processor=$7 platform=$8

pillow=13.0.0 pillow_sha=cdcd1ba258178f7356d74170c9a81ba4eab6a5d55748bc402a5a2a6fe6be3510
pillow_url=https://files.pythonhosted.org/packages/ce/a4/9cc30690a394a8305e8be4c9036aa16d0dfddadd09079860b582f562496d/pillow-$pillow.tar.gz
jpeg=3.2.1 jpeg_sha=c27ad72a68da151177929aa969ae773a2da5ac2af9ce946079314fdac8cece7f
jpeg_url=https://github.com/libjpeg-turbo/libjpeg-turbo/releases/download/$jpeg/libjpeg-turbo-$jpeg.tar.gz
zlib=1.4 zlib_sha=02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584
zlib_url=https://github.com/madler/zlib/releases/download/v$zlib/zlib-$zlib.tar.gz
# What Pillow's build needs on this computer.
tools="setuptools==84.2.1 --hash=sha256:ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2
pybind11==3.1.0 --hash=sha256:b8488090f8acffbcb6b5d6a85571a6827a0a2981ffb75e5a0b27b87c4a6b7dd0"
flags="-O2 -fPIC $cpu_flags -ffile-prefix-map=$work/build=build"

mkdir -p "$work/dl"
fetch() { # fetch URL SHA256: the file, checked, in $work/dl
    file="$work/dl/${1##*/}"
    [ -f "$file" ] || { curl -fL --retry 3 -o "$file.part" "$1" && mv "$file.part" "$file"; }
    echo "$2  $file" | sha256sum -c - >/dev/null || { echo "$file does not match its pinned SHA-256" >&2; exit 1; }
}
fetch "$pillow_url" "$pillow_sha"
fetch "$jpeg_url" "$jpeg_sha"
fetch "$zlib_url" "$zlib_sha"

# Built once for these inputs; a release reuses it.
stamp="pillow-$pillow jpeg-$jpeg zlib-$zlib $(sha256sum "$target_python" | cut -c1-16) $(printf %s "$flags" | sha256sum | cut -c1-16)"
out="$work/out"
if [ "$(cat "$out/STAMP" 2>/dev/null)" != "$stamp" ]; then
    rm -rf "$work/build" "$out"
    mkdir -p "$work/build" "$out"
    b="$work/build" prefix="$work/build/prefix"
    export CC="${cross}gcc" AR="${cross}ar" RANLIB="${cross}ranlib"

    echo "== zlib $zlib"
    tar -C "$b" -xzf "$work/dl/zlib-$zlib.tar.gz"
    (cd "$b/zlib-$zlib" && CFLAGS="$flags" ./configure --static --prefix="$prefix" >/dev/null && make -s -j4 >/dev/null && make -s install >/dev/null)

    echo "== libjpeg-turbo $jpeg"
    tar -C "$b" -xzf "$work/dl/libjpeg-turbo-$jpeg.tar.gz"
    cmake -S "$b/libjpeg-turbo-$jpeg" -B "$b/jpeg-build" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR="$processor" -DCMAKE_C_COMPILER="$CC" \
        -DCMAKE_C_FLAGS="$flags" -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib \
        -DENABLE_SHARED=OFF -DENABLE_STATIC=ON -DWITH_TURBOJPEG=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON >/dev/null
    cmake --build "$b/jpeg-build" -j4 >/dev/null
    cmake --install "$b/jpeg-build" >/dev/null

    echo "== Pillow $pillow"
    # The player's headers and build settings, from its Python.
    tar -C "$b" -xzf "$target_python" --wildcards 'python/include' 'python/lib/python3.*/_sysconfigdata_*.py'
    mkdir -p "$b/sysconfig"
    cp "$b"/python/lib/python3.*/_sysconfigdata_*.py "$b/sysconfig/"
    include=$(ls -d "$b"/python/include/python3.*)
    sysconfig=$(basename "$b"/sysconfig/_sysconfigdata_*.py .py)
    "$host_python" -m venv "$b/venv"
    printf '%s\n' "$tools" > "$b/tools.txt"
    "$b/venv/bin/python" -m pip install --quiet --disable-pip-version-check --require-hashes --only-binary=:all: -r "$b/tools.txt"
    tar -C "$b" -xzf "$work/dl/pillow-$pillow.tar.gz"
    (
        cd "$b/pillow-$pillow"
        export _PYTHON_HOST_PLATFORM="$platform" _PYTHON_SYSCONFIGDATA_NAME="$sysconfig" PYTHONPATH="$b/sysconfig"
        # pkg-config names only the libraries built above, never this
        # computer's own.
        export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" PKG_CONFIG_PATH=""
        export LDSHARED="$CC -shared" CFLAGS="$flags -I$prefix/include -I$include" LDFLAGS="-L$prefix/lib" CPPFLAGS="" OPT=""
        set --
        for feature in tiff freetype raqm lcms webp jpeg2000 imagequant xcb avif fribidi harfbuzz; do
            set -- "$@" -C "$feature=disable"
        done
        "$b/venv/bin/python" -m pip wheel . --quiet --disable-pip-version-check --no-build-isolation --no-deps -w "$out" \
            -C platform-guessing=disable -C jpeg=enable -C zlib=enable "$@"
    )
    printf '%s\n' "$stamp" > "$out/STAMP"
fi
wheel=$(ls "$out"/pillow-*.whl)
unzip -q -o "$wheel" -d "$site"
# The licenses of what is linked into it, beside Pillow's own.
licenses="$site/PIL/licenses"
mkdir -p "$licenses"
tar -xzOf "$work/dl/libjpeg-turbo-$jpeg.tar.gz" "libjpeg-turbo-$jpeg/LICENSE.md" > "$licenses/libjpeg-turbo-LICENSE.md"
tar -xzOf "$work/dl/libjpeg-turbo-$jpeg.tar.gz" "libjpeg-turbo-$jpeg/README.ijg" > "$licenses/libjpeg-turbo-README.ijg"
tar -xzOf "$work/dl/zlib-$zlib.tar.gz" "zlib-$zlib/LICENSE" > "$licenses/zlib-LICENSE"
echo "$(basename "$wheel")"
