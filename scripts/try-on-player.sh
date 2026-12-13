#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Runs on the player. Stops Reborn, runs Sonora with the given arguments,
# then starts Reborn again whatever happened.
D=/data/apps/sonora
/etc/init.d/S90reborn stop
sleep 1
pid=$(cat /run/reborn/process.pid 2>/dev/null)
[ -n "$pid" ] && kill "$pid" 2>/dev/null
n=0
while [ -n "$pid" ] && [ -d "/proc/$pid" ] && [ $n -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
SONORA_DEBUG=1 "${SONORA_BIN:-$D/sonora-y2}" "$@"
echo "exit=$?"
/etc/init.d/S90reborn start
echo "reborn restarted"
