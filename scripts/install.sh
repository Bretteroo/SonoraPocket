#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Put a release from dist/ on a player being worked on, over the way in
# that its device.env names (PLAYER_SSH).
#
#   install.sh DEVICE            copy the release to the player
#   install.sh DEVICE --boot     also make Sonora Pocket the app the player
#                                starts
#   install.sh DEVICE --unboot   give the player back to its system's own app
#   install.sh DEVICE --remove   give it back and delete Sonora Pocket
#
# Copying is the same on every player: the runtime and the version are
# unpacked beside what is there and moved into place whole. What --boot and
# --unboot do is the player's own, in its device.env: the functions
# player_boot and player_unboot, and player_remove for anything --remove
# has to take away besides the app's folder. Each may use $ssh, $root and
# $top.
set -eu
NO_TOOLCHAIN=1
. "$(dirname "$0")/device-env.sh"
shift
dist="$top/dist"
[ -n "$ssh" ] && [ -n "$root" ] || { echo "devices/$device/device.env must give PLAYER_SSH and INSTALL_ROOT" >&2; exit 1; }
hook() { # hook NAME: run the player's function of that name, if it has one
    if command -v "$1" >/dev/null 2>&1; then "$1"; else echo "devices/$device/device.env has no $1" >&2; return 1; fi
}

case "${1:-}" in
    --unboot) hook player_unboot; exit 0 ;;
    --remove)
        hook player_unboot
        ! command -v player_remove >/dev/null 2>&1 || player_remove
        $ssh "rm -rf $root; sync; echo 'Sonora Pocket is removed.'"
        exit 0 ;;
    --boot | "") ;;
    *) echo "usage: install.sh DEVICE [--boot | --unboot | --remove]" >&2; exit 2 ;;
esac

manifest="$dist/manifest-$device.json"
[ -f "$manifest" ] || { echo "no release for $device in dist/: run scripts/build-release.sh $device" >&2; exit 1; }
field() { sed -n "s/.*\"$1\": *\"\([^\"]*\)\".*/\1/p" "$manifest" | head -1; }
version=$(field version)
runtime=$(field id)
app_file="sonora-pocket-$device-app-$version.tar.gz"
runtime_file="sonora-pocket-$device-runtime-$runtime.tar.gz"

if [ -n "${PLAYER_CHECK:-}" ]; then
    $ssh "$PLAYER_CHECK" || { echo "the player does not run the system devices/$device was written for" >&2; exit 1; }
fi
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
    [ -x $root/versions/$version.new/sonora-pocket ]
    rm -rf $root/versions/$version
    mv $root/versions/$version.new $root/versions/$version
    cd $root
    rm -f current.next
    ln -s versions/$version current.next
    mv -T current.next current
    rm -f state/starting
    sync" < "$dist/$app_file"
echo "installed $version in $root"

[ "${1:-}" != "--boot" ] || hook player_boot
exit 0
