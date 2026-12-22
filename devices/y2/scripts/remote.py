#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Press a Y2's keys and look at its screen from a computer, over USB.

  remote.py [KEY ...] [--look FILE]

This is the app the player is running, so every press is a real one: a room
in hand plays, stops, or changes volume. The keys go in at the kernel, as the
buttons' own do, and --look asks the app for the picture on its screen.

Keys: cw and ccw (a notch of the wheel, cw:5 for five), ok, back, prev, next,
play, up, down (the volume), power. hold:power, hold:up, and hold:down hold a
key. The others cannot be held from here: their driver reads the real button
every few milliseconds and lets the key go. wait:2 waits two seconds.

Y2_SSH is the command that reaches the player (default: ssh root@10.42.0.1).
"""

import os
import shlex
import subprocess
import sys

CODES = {"cw": 108, "ccw": 103, "ok": 28, "back": 158, "prev": 105, "next": 106, "play": 164, "down": 114, "up": 115, "power": 116}
HOLD = {"power": 1.6, "up": 0.9, "down": 0.9}

# Runs on the player, with the backend's Python.
THERE = r'''
import glob, struct, sys, time
nodes = []
for name in glob.glob("/sys/class/input/event*/device/name"):
    words = open(name).read().strip()
    if words in ("APT32F click-wheel", "Y2 navigation buttons", "mtk-pmic-keys", "mt6582-keypad"):
        at = name.split("/")[4]
        bits = open("/sys/class/input/%s/device/capabilities/key" % at).read().split()
        have = 0
        for word in bits:
            have = have << 32 | int(word, 16)
        nodes.append((open("/dev/input/" + at, "wb", buffering=0), have))
def send(code, down):
    # A key the device has not is dropped by the kernel.
    node = next(n for n, have in nodes if have >> code & 1)
    node.write(struct.pack("llHHi", 0, 0, 1, code, down) + struct.pack("llHHi", 0, 0, 0, 0, 0))
for step in sys.argv[1:]:
    code, held, after = step.split(",")
    if int(code):
        send(int(code), 1)
        time.sleep(float(held))
        send(int(code), 0)
    time.sleep(float(after))
'''


def main():
    args = sys.argv[1:]
    look = None
    if "--look" in args:
        at = args.index("--look")
        look = args[at + 1]
        del args[at:at + 2]
    steps = []
    for arg in args:
        name, _, more = arg.partition(":")
        if name == "wait":
            steps.append(f"0,0,{float(more)}")
        elif name == "hold":
            if more not in HOLD:
                sys.exit(f"{more} cannot be held from here; only {', '.join(HOLD)} can")
            steps.append(f"{CODES[more]},{HOLD[more]},0.4")
        elif name in ("cw", "ccw"):
            steps += [f"{CODES[name]},0.01,0.12"] * int(more or 1)
        else:
            steps.append(f"{CODES[name]},0.06,0.5")
    ssh = shlex.split(os.environ.get("Y2_SSH", "ssh root@10.42.0.1"))
    if steps:
        python = "$(ls -d /data/apps/sonora/runtimes/*/python/bin/python3.* | grep -v config | tail -1)"
        subprocess.run(ssh + [f"{python} - {' '.join(steps)}"], input=THERE.encode(), check=True)
    if look:
        there = "rm -f /run/reborn/screen.png; kill -USR1 $(cat /run/reborn/process.pid); for i in 1 2 3 4 5 6 7 8 9 10; do [ -f /run/reborn/screen.png ] && break; usleep 200000; done; cat /run/reborn/screen.png"
        picture = subprocess.run(ssh + [there], stdout=subprocess.PIPE, check=True).stdout
        with open(look, "wb") as file:
            file.write(picture)


main()
