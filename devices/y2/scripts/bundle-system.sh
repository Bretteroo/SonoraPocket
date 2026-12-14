#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Name a Y2Linux release for the next Sonora Pocket release to bundle.
#
#   devices/y2/scripts/bundle-system.sh TAG [--out FILE]
#
# TAG is the Y2Linux release's tag on GitHub (baseline-322). This fetches
# that release's update manifest, and writes devices/y2/SYSTEM-UPDATE: its
# name, its sequence, where its manifest is and the manifest's SHA-256.
# scripts/build-release.sh y2 then signs those into the release, and a
# player running that release offers the system update on its Updates
# page. Nothing of Y2Linux is copied: the player's own updater fetches the
# package from Y2Linux's release and checks it with Y2Linux's keys.
#
# Remove devices/y2/SYSTEM-UPDATE (or run with --none) for a release that
# bundles no system update. Build the restore package for the same release
# with devices/y2/scripts/make-firmware.py --restore.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../SYSTEM-UPDATE"
tag=
while [ $# -gt 0 ]; do
    case $1 in
    --out) out=$2; shift 2 ;;
    --none) rm -f "$out"; echo "no system update is bundled"; exit 0 ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) tag=$1; shift ;;
    esac
done
[ -n "$tag" ] || { echo "usage: bundle-system.sh TAG [--out FILE] | --none" >&2; exit 2; }
case $tag in *[!A-Za-z0-9._-]*) echo "not a tag: $tag" >&2; exit 2 ;; esac

url="https://github.com/SchulzCode/Y2Linux/releases/download/$tag/manifest.json"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --max-filesize 65536 -o "$work/manifest.json" "$url"
sha=$(sha256sum "$work/manifest.json" | cut -d' ' -f1)
python3 - "$work/manifest.json" "$url" "$sha" "$out" <<'PY'
import json, re, sys
path, url, sha, out = sys.argv[1:]
m = json.load(open(path))
release, sequence = m.get("release_version"), m.get("sequence")
if not (isinstance(release, str) and re.fullmatch(r"[A-Za-z0-9._+-]+", release)) or not isinstance(sequence, int) or sequence < 1:
    sys.exit("bundle-system: the manifest names no release_version and sequence")
with open(out, "w") as f:
    f.write("# The Y2Linux release the next Sonora Pocket release bundles\n")
    f.write("# (devices/y2/scripts/bundle-system.sh). Signed into the release.\n")
    f.write(f"release {release}\nsequence {sequence}\nurl {url}\nsha256 {sha}\n")
print(f"bundling Y2Linux {release} (sequence {sequence}) in {out}")
PY
