#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Runs on the player. Stops Reborn, runs Sonora Pocket with the given arguments,
# then starts Reborn again whatever happened. A backend left running by the
# app the player boots is used for the run; one this run started is
# stopped afterward unless the player boots Sonora Pocket.
D=/data/apps/sonora
/etc/init.d/S90reborn stop
sleep 1
pid=$(cat /run/reborn/process.pid 2>/dev/null)
[ -n "$pid" ] && kill "$pid" 2>/dev/null
n=0
while [ -n "$pid" ] && [ -d "/proc/$pid" ] && [ $n -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
SONORA_DEBUG=1 "${SONORA_BIN:-$D/sonora-pocket}" "$@"
echo "exit=$?"
if [ ! -L /usr/bin/reborn ]; then
    pid=$(sed -n 's/^pid=//p' $D/state/backend 2>/dev/null)
    [ -n "$pid" ] && grep -q backend /proc/$pid/cmdline 2>/dev/null && kill "$pid"
    rm -f $D/state/backend
fi
/etc/init.d/S90reborn start
echo "reborn restarted"
