#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Put a release from dist/ on a Y2 running Y2Linux, over SSH.
#
#   scripts/install.sh            copy the release to /data/apps/sonora
#   scripts/install.sh --boot     also make Sonora the app the player starts
#   scripts/install.sh --unboot   give the player back to Reborn
#
#   Y2_SSH   how to reach the player (default: ssh root@10.42.0.1)
#
# --boot moves /usr/bin/reborn aside to /usr/bin/reborn.orig and links Sonora
# in its place, so the platform's own supervisor starts it. A Y2Linux system
# update puts Reborn back; run --boot again afterward.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dist="$(dirname "$here")/dist"
ssh=${Y2_SSH:-ssh root@10.42.0.1}
root=/data/apps/sonora

boot() {
    $ssh "set -e
        [ -x $root/current/sonora-y2 ] || { echo 'Sonora is not installed'; exit 1; }
        /etc/init.d/S90reborn stop >/dev/null 2>&1 || true
        sleep 3
        if [ ! -L /usr/bin/reborn ]; then mv /usr/bin/reborn /usr/bin/reborn.orig; fi
        ln -sfn $root/current/sonora-y2 /usr/bin/reborn
        sync
        /etc/init.d/S90reborn start
        echo 'Sonora is now the foreground app.'"
}

unboot() {
    $ssh "set -e
        [ -f /usr/bin/reborn.orig ] || { echo 'Reborn was not moved aside; nothing to do'; exit 0; }
        /etc/init.d/S90reborn stop >/dev/null 2>&1 || true
        sleep 3
        rm -f /usr/bin/reborn
        mv /usr/bin/reborn.orig /usr/bin/reborn
        sync
        /etc/init.d/S90reborn start
        echo 'Reborn is the foreground app again.'"
}

case "${1:-}" in
    --unboot) unboot; exit 0 ;;
    --boot | "") ;;
    *) echo "usage: install.sh [--boot | --unboot]" >&2; exit 2 ;;
esac

[ -f "$dist/manifest.json" ] || { echo "no release in dist/: run scripts/build-release.sh" >&2; exit 1; }
field() { sed -n "s/.*\"$1\": *\"\([^\"]*\)\".*/\1/p" "$dist/manifest.json" | head -1; }
version=$(field version)
runtime=$(field id)
app_file="sonora-y2-app-$version.tar.gz"
runtime_file="sonora-y2-runtime-$runtime.tar.gz"

$ssh "grep -q y2-platform-v1 /etc/y2linux/platform-contract" || { echo "the player does not look like Y2Linux" >&2; exit 1; }
$ssh "mkdir -p $root/versions $root/runtimes $root/state $root/logs $root/data && chmod 700 $root"

if $ssh "[ -x $root/runtimes/$runtime/python/bin/python3 ]"; then
    echo "runtime $runtime is already there"
else
    echo "copying runtime $runtime"
    $ssh "set -e
        rm -rf $root/runtimes/$runtime.new
        mkdir -p $root/runtimes/$runtime.new
        gzip -dc | tar -x -f - -C $root/runtimes/$runtime.new
        [ -x $root/runtimes/$runtime.new/python/bin/python3 ]
        rm -rf $root/runtimes/$runtime
        mv $root/runtimes/$runtime.new $root/runtimes/$runtime" < "$dist/$runtime_file"
fi

echo "copying version $version"
$ssh "set -e
    rm -rf $root/versions/$version.new
    mkdir -p $root/versions/$version.new
    gzip -dc | tar -x -f - -C $root/versions/$version.new
    [ -x $root/versions/$version.new/sonora-y2 ]
    rm -rf $root/versions/$version
    mv $root/versions/$version.new $root/versions/$version
    cd $root
    rm -f current.next
    ln -s versions/$version current.next
    mv -T current.next current
    rm -f state/starting
    sync" < "$dist/$app_file"
echo "installed $version in $root"

[ "${1:-}" = "--boot" ] && boot
exit 0
