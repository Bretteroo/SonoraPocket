#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Put a release from dist/ on a Y2 running Y2Linux, over SSH.
#
#   install.sh            copy the release to /data/apps/sonora
#   install.sh --boot     also make Sonora Pocket the app the player starts
#   install.sh --unboot   give the player back to Reborn
#   install.sh --remove   give it back and delete Sonora Pocket
#
#   Y2_SSH   how to reach the player (default: ssh root@10.42.0.1)
#
# --boot moves /usr/bin/reborn aside to /usr/bin/reborn.orig and links Sonora
# Pocket in its place, so the platform's own supervisor starts it. It also
# installs /etc/init.d/S91sonora-keys, a watcher that switches from Reborn
# back to Sonora Pocket when both volume keys are held for three seconds,
# and /etc/init.d/S45sonora-backend, which starts the backend early in the
# player's start-up. A Y2Linux system update undoes all of it; run --boot
# again afterward.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dist="$(cd "$here/../../.." && pwd)/dist"
ssh=${Y2_SSH:-ssh root@10.42.0.1}
root=/data/apps/sonora

boot() {
    $ssh "set -e
        [ -x $root/current/sonora-pocket ] || { echo 'Sonora Pocket is not installed'; exit 1; }
        /etc/init.d/S90reborn stop >/dev/null 2>&1 || true
        sleep 3
        $root/current/sonora-pocket --front sonora
        /etc/init.d/S90reborn start
        echo 'Sonora Pocket is now the app the player starts.'"
    # The watcher that brings Sonora Pocket back from Reborn.
    $ssh 'cat > /etc/init.d/S91sonora-keys && chmod 755 /etc/init.d/S91sonora-keys && /etc/init.d/S91sonora-keys restart' < "$here/S91sonora-keys"
    # The backend, started early in the player's start-up.
    $ssh 'cat > /etc/init.d/S45sonora-backend && chmod 755 /etc/init.d/S45sonora-backend' < "$here/S45sonora-backend"
}

# The backend outlives the app that started it (state/backend records it);
# with Reborn in front, nothing would stop it.
stop_backend="pid=\$(sed -n 's/^pid=//p' $root/state/backend 2>/dev/null)
        [ -n \"\$pid\" ] && grep -q backend /proc/\$pid/cmdline 2>/dev/null && kill \$pid
        rm -f $root/state/backend"

remove() {
    unboot
    $ssh "/etc/init.d/S91sonora-keys stop 2>/dev/null; rm -f /etc/init.d/S91sonora-keys /etc/init.d/S45sonora-backend; rm -rf $root; sync; echo 'Sonora Pocket is removed.'"
}

unboot() {
    $ssh "set -e
        [ -f /usr/bin/reborn.orig ] || { echo 'Reborn is already the app the player starts'; exit 0; }
        /etc/init.d/S90reborn stop >/dev/null 2>&1 || true
        sleep 3
        $root/current/sonora-pocket --front reborn
        $stop_backend
        /etc/init.d/S90reborn start
        echo 'Reborn is the app the player starts again.'"
}

case "${1:-}" in
    --unboot) unboot; exit 0 ;;
    --remove) remove; exit 0 ;;
    --boot | "") ;;
    *) echo "usage: install.sh [--boot | --unboot | --remove]" >&2; exit 2 ;;
esac

manifest="$dist/manifest-y2.json"
[ -f "$manifest" ] || { echo "no release for the Y2 in dist/: run scripts/build-release.sh y2" >&2; exit 1; }
field() { sed -n "s/.*\"$1\": *\"\([^\"]*\)\".*/\1/p" "$manifest" | head -1; }
version=$(field version)
runtime=$(field id)
app_file="sonora-pocket-y2-app-$version.tar.gz"
runtime_file="sonora-pocket-y2-runtime-$runtime.tar.gz"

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

[ "${1:-}" = "--boot" ] && boot
exit 0
