#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Build a release of Sonora for the Y2: the app archive, the runtime archive
# and the manifest that names them. The result goes in dist/.
#
#   Y2_TOOLCHAIN_BIN, Y2_SYSROOT_LIB   as for build-device.sh
#   Y2_CACHE         where downloads are kept (default ~/.cache/sonora-y2)
#   Y2_RELEASE_KEY   the Ed25519 private key that signs the manifest
#                    (default ~/.config/sonora-y2/release-key.pem). Its public
#                    half must be the one in update/release-key.pub.
#   Y2LINUX_RELEASE  Y2Linux's first-install release (folder or zip). When
#                    set, dist/ also gets the package owners flash to go from
#                    a stock player to Sonora (scripts/make-firmware.py).
#
# Needs: cargo with the armv7-unknown-linux-gnueabihf target, python3 with pip,
# curl, openssl 3, tar, unzip, sha256sum, xxd. Run scripts/fetch-sonora.sh first.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
top=$(dirname "$here")
cache=${Y2_CACHE:-$HOME/.cache/sonora-y2}
key=${Y2_RELEASE_KEY:-$HOME/.config/sonora-y2/release-key.pem}

# The Python the backend runs on. Change RUNTIME_ID whenever anything in the
# runtime archive changes; players fetch a runtime only when its id is new.
PY_RELEASE=20261211
PY_FILE="cpython-3.13.18+$PY_RELEASE-armv7-unknown-linux-gnueabihf-install_only_stripped.tar.gz"
PY_SHA256=80f22d9f5009648189c6d145747976d562fb3e2805878648ae3d85ed517eca77
PY_URL="https://github.com/astral-sh/python-build-standalone/releases/download/$PY_RELEASE/$(printf %s "$PY_FILE" | sed 's/+/%2B/')"
RUNTIME_ID=py3.13.18-1

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$top/Cargo.toml" | head -1)
# A build sent to a player being worked on (scripts/push-wifi.sh) carries the
# time it was made, so that each is newer than the last and every one older
# than the next real release: 0.1.0+20261213153000 comes after 0.1.0 and
# before 0.1.1.
[ -z "${DEV_BUILD:-}" ] || version="$version+$(date -u +%Y%m%d%H%M%S)"
[ -d "$top/sonora-src/app/backend" ] || { echo "run scripts/fetch-sonora.sh first" >&2; exit 1; }
[ -f "$key" ] || { echo "no release key at $key" >&2; exit 1; }
have=$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | xxd -p -c 64)
[ "$have" = "$(cat "$top/update/release-key.pub")" ] || { echo "the key at $key is not the one in update/release-key.pub" >&2; exit 1; }

dist="$top/dist"
work="$cache/release-work"
rm -rf "$work" "$dist"
mkdir -p "$work" "$dist" "$cache/dl" "$cache/wheels"

echo "== the player binary, version $version"
"$here/build-device.sh"

echo "== the app archive"
app="$work/app"
mkdir -p "$app/app"
cp "$top/target/armv7-unknown-linux-gnueabihf/release/sonora-y2" "$app/sonora-y2"
cp -r "$top/sonora-src/app/backend" "$top/sonora-src/app/themes" "$top/sonora-src/app/pyproject.toml" "$app/app/"
cp "$top/LICENSE" "$top/THIRD-PARTY-NOTICES.md" "$app/"
printf '%s\n' "$version" > "$app/VERSION"
printf '%s\n' "$RUNTIME_ID" > "$app/RUNTIME"
cat "$top/SONORA_PIN" > "$app/SONORA_PIN"
app_file="sonora-y2-app-$version.tar.gz"
tar -C "$app" --owner=0 --group=0 --sort=name -czf "$dist/$app_file" .

echo "== the runtime archive"
if [ ! -f "$cache/dl/$PY_FILE" ]; then
    curl -fL --retry 3 -o "$cache/dl/$PY_FILE.part" "$PY_URL"
    mv "$cache/dl/$PY_FILE.part" "$cache/dl/$PY_FILE"
fi
echo "$PY_SHA256  $cache/dl/$PY_FILE" | sha256sum -c - >/dev/null
python3 -m pip download --quiet --disable-pip-version-check --no-deps --require-hashes --only-binary=:all: \
    --python-version 3.13 --implementation cp --abi cp313 --abi abi3 --abi none \
    --platform manylinux_2_31_armv7l --platform manylinux_2_17_armv7l --platform manylinux2014_armv7l --platform linux_armv7l --platform any \
    --extra-index-url https://www.piwheels.org/simple \
    -r "$here/requirements-y2.txt" -d "$cache/wheels"
runtime="$work/runtime"
mkdir -p "$runtime/site"
tar -C "$runtime" -xzf "$cache/dl/$PY_FILE"
# Parts of Python the backend never uses.
lib="$runtime/python/lib/python3.13"
rm -rf "$lib/idlelib" "$lib/ensurepip" "$lib/tkinter" "$lib/turtledemo" "$lib/pydoc_data" "$lib/test" "$lib/site-packages"/* \
    "$runtime/python/share" "$runtime/python/include" "$runtime/python/lib/pkgconfig" "$runtime/python/lib/tcl"* "$runtime/python/lib/tk"* "$runtime/python/lib/itcl"* "$runtime/python/lib/thread"*
find "$runtime/python" -name '*.a' -delete
grep -v '^#' "$here/requirements-y2.txt" | grep . | while read -r pin _; do
    name=$(printf %s "${pin%%==*}" | tr '-' '_'); ver=${pin##*==}
    wheel=$(ls "$cache/wheels" | grep -i "^$name-$ver-" | head -1)
    [ -n "$wheel" ] || { echo "no wheel for $pin" >&2; exit 1; }
    unzip -q -o "$cache/wheels/$wheel" -d "$runtime/site"
done
printf '%s\n' "$RUNTIME_ID" > "$runtime/RUNTIME"
runtime_file="sonora-y2-runtime-$RUNTIME_ID.tar.gz"
tar -C "$runtime" --owner=0 --group=0 --sort=name -czf "$dist/$runtime_file" .

echo "== the manifest"
app_sha=$(sha256sum "$dist/$app_file" | cut -d' ' -f1); app_size=$(stat -c %s "$dist/$app_file")
rt_sha=$(sha256sum "$dist/$runtime_file" | cut -d' ' -f1); rt_size=$(stat -c %s "$dist/$runtime_file")
# The Y2Linux app contract the code was written against.
platform_api=$(sed -n 's/^pub const API: u64 = \([0-9]*\);$/\1/p' "$here/../update/src/platform.rs")
[ -n "$platform_api" ] || { echo "no platform contract number in update/src/platform.rs" >&2; exit 1; }
printf 'sonora-y2 update v1\n%s\n%s %s\n%s %s %s\nplatform %s\n' "$version" "$app_sha" "$app_size" "$RUNTIME_ID" "$rt_sha" "$rt_size" "$platform_api" > "$work/signed"
signature=$(openssl pkeyutl -sign -inkey "$key" -rawin -in "$work/signed" | xxd -p -c 256)
cat > "$dist/manifest.json" <<JSON
{
  "version": "$version",
  "app": {"url": "$app_file", "sha256": "$app_sha", "size": $app_size},
  "runtime": {"id": "$RUNTIME_ID", "url": "$runtime_file", "sha256": "$rt_sha", "size": $rt_size},
  "platform": {"api": $platform_api},
  "signature": "$signature"
}
JSON
rm -rf "$work"
if [ -n "${Y2LINUX_RELEASE:-}" ] && [ -z "${DEV_BUILD:-}" ]; then
    echo "== the package for a stock player"
    python3 "$here/make-firmware.py" "$Y2LINUX_RELEASE"
fi
ls -l "$dist"
