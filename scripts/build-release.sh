#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Build a release of Sonora Pocket for one player: the app archive, the
# runtime archive and the signed manifest that names them, in dist/.
#
#   scripts/build-release.sh DEVICE
#
# Releases for several players share dist/ and one published release; each
# player's files carry its id (sonora-pocket-y2-app-0.1.0.tar.gz,
# manifest-y2.json), and building one player's leaves the others' alone.
#
#   SONORA_CACHE        where downloads are kept (default ~/.cache/sonora-pocket)
#   SONORA_RELEASE_KEY  the Ed25519 private key that signs the manifest
#                       (default ~/.config/sonora-pocket/release-key.pem). Its
#                       public half must be the one in update/release-key.pub.
#   DEV_BUILD           when set, number the build after the time it was made
#   SYSTEM_UPDATE       the file naming a system release to bundle (default
#                       devices/DEVICE/SYSTEM-UPDATE, where a player's
#                       scripts write one; with none, none is bundled)
#
# The player's facts, and anything it adds after a release is built, are in
# devices/DEVICE/device.env.
#
# Needs: cargo with the player's Rust target, python3 with pip, curl,
# openssl 3, tar, unzip, sha256sum, xxd. Run scripts/fetch-sonora.sh first.
set -eu
. "$(dirname "$0")/device-env.sh"
here="$top/scripts"
cache=${SONORA_CACHE:-$HOME/.cache/sonora-pocket}
key=${SONORA_RELEASE_KEY:-$HOME/.config/sonora-pocket/release-key.pem}
PY_URL="https://github.com/astral-sh/python-build-standalone/releases/download/$PY_RELEASE/$(printf %s "$PY_FILE" | sed 's/+/%2B/')"

# The player's Python version, run here: it compiles the backend and its
# packages to bytecode, so that the player loads them without compiling
# (on a slow player, compiling them all at start-up takes several times as
# long as loading them). Unchecked: the files never change once installed.
host_python() {
    [ -n "${HOST_PY_FILE:-}" ] || return 1
    if [ ! -x "$cache/host-python/$HOST_PY_FILE/python/bin/python3" ]; then
        if [ ! -f "$cache/dl/$HOST_PY_FILE" ]; then
            curl -fL --retry 3 -o "$cache/dl/$HOST_PY_FILE.part" "https://github.com/astral-sh/python-build-standalone/releases/download/$PY_RELEASE/$(printf %s "$HOST_PY_FILE" | sed 's/+/%2B/')"
            mv "$cache/dl/$HOST_PY_FILE.part" "$cache/dl/$HOST_PY_FILE"
        fi
        echo "$HOST_PY_SHA256  $cache/dl/$HOST_PY_FILE" | sha256sum -c - >/dev/null
        rm -rf "$cache/host-python/$HOST_PY_FILE"
        mkdir -p "$cache/host-python/$HOST_PY_FILE"
        tar -C "$cache/host-python/$HOST_PY_FILE" -xzf "$cache/dl/$HOST_PY_FILE"
    fi
    echo "$cache/host-python/$HOST_PY_FILE/python/bin/python3"
}
compile_bytecode() {
    py=$(host_python) || return 0
    "$py" -I -m compileall -q -j 0 --invalidation-mode unchecked-hash "$@" >/dev/null
}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$top/Cargo.toml" | head -1)
# A build sent to a player being worked on (push-wifi.sh) carries the time
# it was made, so that each is newer than the last and every one older than
# the next real release: 0.1.0+20261213153000 comes after 0.1.0 and before
# 0.1.1.
[ -z "${DEV_BUILD:-}" ] || version="$version+$(date -u +%Y%m%d%H%M%S)"
[ -d "$top/sonora-src/app/backend" ] || { echo "run scripts/fetch-sonora.sh first" >&2; exit 1; }
[ -f "$key" ] || { echo "no release key at $key" >&2; exit 1; }
have=$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | xxd -p -c 64)
[ "$have" = "$(cat "$top/update/release-key.pub")" ] || { echo "the key at $key is not the one in update/release-key.pub" >&2; exit 1; }

dist="$top/dist"
work="$cache/release-work-$device"
name="sonora-pocket-$device"
rm -rf "$work"
mkdir -p "$work" "$dist" "$cache/dl" "$cache/wheels"
rm -f "$dist/$name-"* "$dist/manifest-$device.json"

echo "== the player binary for $device, version $version"
"$here/build-device.sh" "$device"

echo "== the app archive"
app="$work/app"
mkdir -p "$app/app"
cp "$program" "$app/sonora-pocket"
cp -r "$top/sonora-src/app/backend" "$top/sonora-src/app/themes" "$top/sonora-src/app/pyproject.toml" "$app/app/"
# Bytecode left beside the source by this computer's own Python is not
# the player's.
find "$app/app" -name __pycache__ -prune -exec rm -rf {} +
cp "$top/LICENSE" "$top/THIRD-PARTY-NOTICES.md" "$app/"
# The license texts and copyright notices of every crate and font built
# into the program, which their licenses ask to go with it.
"$here/make-licenses.py" "$RUST_TARGET" "$PACKAGE" "$app/THIRD-PARTY-LICENSES.txt"
# Doom: a separate program under the GNU GPL, with its complete source.
cp "$top/target/doom/$device/sonora-doom" "$app/sonora-doom"
mkdir -p "$app/doom"
cp -r "$top/doom/LICENSE" "$top/doom/README.md" "$top/doom/engine" "$top/doom/sonora" "$app/doom/"
printf '%s\n' "$version" > "$app/VERSION"
printf '%s\n' "$RUNTIME_ID" > "$app/RUNTIME"
printf '%s\n' "$device" > "$app/DEVICE"
# The backend's fingerprint: its files and the runtime it runs on. A player
# keeps a running backend across an update whose fingerprint is the same.
( cd "$app" && { printf 'runtime %s\n' "$RUNTIME_ID"; find app -type f | LC_ALL=C sort | xargs sha256sum; } | sha256sum | cut -d' ' -f1 ) > "$app/BACKEND"
cat "$top/sonora-src/PIN" > "$app/SONORA_PIN"
# After the fingerprint, which is of the source alone.
compile_bytecode "$app/app"
app_file="$name-app-$version.tar.gz"
tar -C "$app" --owner=0 --group=0 --sort=name -czf "$dist/$app_file" .

echo "== the runtime archive"
if [ ! -f "$cache/dl/$PY_FILE" ]; then
    curl -fL --retry 3 -o "$cache/dl/$PY_FILE.part" "$PY_URL"
    mv "$cache/dl/$PY_FILE.part" "$cache/dl/$PY_FILE"
fi
echo "$PY_SHA256  $cache/dl/$PY_FILE" | sha256sum -c - >/dev/null
platforms=""
for p in $WHEEL_PLATFORMS any; do platforms="$platforms --platform $p"; done
# shellcheck disable=SC2086
python3 -m pip download --quiet --disable-pip-version-check --no-deps --require-hashes --only-binary=:all: \
    --python-version 3.13 --implementation cp --abi cp313 --abi abi3 --abi none $platforms \
    ${WHEEL_INDEX:+--extra-index-url "$WHEEL_INDEX"} \
    -r "$top/devices/$device/requirements.txt" -d "$cache/wheels"
runtime="$work/runtime"
mkdir -p "$runtime/site"
tar -C "$runtime" -xzf "$cache/dl/$PY_FILE"
# Parts of Python the backend never uses.
lib="$runtime/python/lib/python3.13"
rm -rf "$lib/idlelib" "$lib/ensurepip" "$lib/tkinter" "$lib/turtledemo" "$lib/pydoc_data" "$lib/test" "$lib/site-packages"/* \
    "$runtime/python/share" "$runtime/python/include" "$runtime/python/lib/pkgconfig" "$runtime/python/lib/tcl"* "$runtime/python/lib/tk"* "$runtime/python/lib/itcl"* "$runtime/python/lib/thread"*
find "$runtime/python" -name '*.a' -delete
grep -v '^#' "$top/devices/$device/requirements.txt" | grep . | while read -r pin _; do
    pkg=$(printf %s "${pin%%==*}" | tr '-' '_'); ver=${pin##*==}
    wheel=$(ls "$cache/wheels" | grep -i "^$pkg-$ver-" | head -1)
    [ -n "$wheel" ] || { echo "no wheel for $pin" >&2; exit 1; }
    unzip -q -o "$cache/wheels/$wheel" -d "$runtime/site"
done
# What the player adds that has no published build for it.
if command -v runtime_extras >/dev/null 2>&1; then
    runtime_extras "$runtime/site" "$(host_python)"
fi
compile_bytecode "$runtime/site" "$runtime/python/lib/python3.13"
printf '%s\n' "$RUNTIME_ID" > "$runtime/RUNTIME"
runtime_file="$name-runtime-$RUNTIME_ID.tar.gz"
tar -C "$runtime" --owner=0 --group=0 --sort=name -czf "$dist/$runtime_file" .

echo "== the manifest"
app_sha=$(sha256sum "$dist/$app_file" | cut -d' ' -f1); app_size=$(stat -c %s "$dist/$app_file")
rt_sha=$(sha256sum "$dist/$runtime_file" | cut -d' ' -f1); rt_size=$(stat -c %s "$dist/$runtime_file")
# The number of the contract with the player's system that the code was
# written against (devices/DEVICE/PLATFORM), or 0 for a system with none.
platform_api=0
if [ -f "$top/devices/$device/PLATFORM" ]; then
    platform_api=$(sed -n 's/^api //p' "$top/devices/$device/PLATFORM")
    [ -n "$platform_api" ] || { echo "no contract number in devices/$device/PLATFORM" >&2; exit 1; }
fi
# A system release bundled with this one: its name, sequence, manifest
# address and the manifest's SHA-256, one word each.
system_file=${SYSTEM_UPDATE:-$top/devices/$device/SYSTEM-UPDATE}
system_json=
system_line=
if [ -f "$system_file" ]; then
    field() { sed -n "s/^$1 //p" "$system_file" | head -1; }
    s_release=$(field release); s_sequence=$(field sequence); s_url=$(field url); s_sha=$(field sha256)
    case "$s_release$s_url$s_sha" in *[[:space:]\"]*) echo "$system_file holds a field with spaces or quotes" >&2; exit 1 ;; esac
    case $s_sequence in ''|*[!0-9]*) echo "$system_file names no sequence" >&2; exit 1 ;; esac
    case $s_url in https://*) ;; *) echo "$system_file names no https address" >&2; exit 1 ;; esac
    [ -n "$s_release" ] && [ ${#s_sha} = 64 ] || { echo "$system_file is incomplete" >&2; exit 1; }
    echo "   bundling system release $s_release"
    system_line="system $s_release $s_sequence $s_sha $s_url"
    system_json="  \"system\": {\"release\": \"$s_release\", \"sequence\": $s_sequence, \"url\": \"$s_url\", \"sha256\": \"$s_sha\"},
"
fi
# The same words update/src/lib.rs checks (signed_text). They stay what
# every earlier version checks; a bundled system part has its own
# signature over them and its line (system_signed_text).
printf 'sonora-pocket update v2\ndevice %s\n%s\n%s %s\n%s %s %s\nplatform %s\n' "$device" "$version" "$app_sha" "$app_size" "$RUNTIME_ID" "$rt_sha" "$rt_size" "$platform_api" > "$work/signed"
signature=$(openssl pkeyutl -sign -inkey "$key" -rawin -in "$work/signed" | xxd -p -c 256)
if [ -n "$system_line" ]; then
    { cat "$work/signed"; printf '%s\n' "$system_line"; } > "$work/signed-system"
    system_signature=$(openssl pkeyutl -sign -inkey "$key" -rawin -in "$work/signed-system" | xxd -p -c 256)
    system_json="${system_json}  \"system_signature\": \"$system_signature\",
"
fi
cat > "$dist/manifest-$device.json" <<JSON
{
  "device": "$device",
  "version": "$version",
  "app": {"url": "$app_file", "sha256": "$app_sha", "size": $app_size},
  "runtime": {"id": "$RUNTIME_ID", "url": "$runtime_file", "sha256": "$rt_sha", "size": $rt_size},
  "platform": {"api": $platform_api},
${system_json}  "signature": "$signature"
}
JSON
rm -rf "$work"
# A release's update: the manifest and the two archives in one zip, kept
# as they are (not compressed), so the updater fetches each one by itself
# as a stretch of the file. It is the file players update from; a build
# sent to a player being worked on is read from dist/ as it lies.
if [ -z "${DEV_BUILD:-}" ]; then
    update_zip="$dist/$name-update-$version.zip"
    python3 -I - "$update_zip" "$dist/manifest-$device.json" "$dist/$app_file" "$dist/$runtime_file" <<'PY'
import os, sys, zipfile
out, *files = sys.argv[1:]
with zipfile.ZipFile(out + ".part", "w", zipfile.ZIP_STORED) as z:
    for f in files:
        z.write(f, os.path.basename(f))
if os.path.getsize(out + ".part") >= 1 << 32:
    sys.exit("the update is past four gigabytes, which the updater does not read")
os.replace(out + ".part", out)
PY
fi
if [ -z "${DEV_BUILD:-}" ] && command -v after_release >/dev/null 2>&1; then
    after_release
fi
ls -l "$dist"
