#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Runs on the player, sent there by dev-run.sh. Stops the system's own
# app, runs Sonora Pocket with the given arguments, then starts that app
# again whatever happened. A backend left running by the app the player
# boots is used for the run; one this run started is stopped afterward
# unless the player boots Sonora Pocket.
#
# From the player's device.env, by way of dev-run.sh:
#   ROOT          where the app is (INSTALL_ROOT)
#   STOP, START   commands that stop and start the system's own app
#                 (SYSTEM_APP_STOP, SYSTEM_APP_START)
#   PIDFILE       where that app records its process, if it does, so the
#                 run waits for it to leave (SYSTEM_APP_PIDFILE)
#   BOOTS_POCKET  a command that succeeds when Sonora Pocket is the app
#                 the player starts (POCKET_IN_FRONT)
#   SONORA_BIN    what to run in place of the app, if anything
D=$ROOT
[ -z "$STOP" ] || $STOP
sleep 1
pid=$([ -z "$PIDFILE" ] || cat "$PIDFILE" 2>/dev/null)
[ -n "$pid" ] && kill "$pid" 2>/dev/null
n=0
while [ -n "$pid" ] && [ -d "/proc/$pid" ] && [ $n -lt 50 ]; do sleep 0.1; n=$((n + 1)); done
SONORA_DEBUG=1 "${SONORA_BIN:-$D/sonora-pocket}" "$@"
echo "exit=$?"
if ! sh -c "$BOOTS_POCKET"; then
    pid=$(sed -n 's/^pid=//p' "$D/state/backend" 2>/dev/null)
    [ -n "$pid" ] && grep -q backend "/proc/$pid/cmdline" 2>/dev/null && kill "$pid"
    rm -f "$D/state/backend"
fi
# What was set for this run is not for the app that starts now.
start=$START
unset ROOT STOP START PIDFILE BOOTS_POCKET SONORA_BIN
[ -z "$start" ] || $start
echo "the system's own app is started again"
