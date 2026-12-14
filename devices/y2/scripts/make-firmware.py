#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Make the package an owner flashes to go from a stock Y2 to Sonora Pocket.

    devices/y2/scripts/make-firmware.py Y2LINUX_RELEASE [--out DIR]

Y2LINUX_RELEASE is Y2Linux's first-install release, unpacked (the folder
with MT6582_Android_scatter.txt) or as its zip. The Sonora Pocket release
is the Y2's in dist/ (scripts/build-release.sh y2).

The package is that release's four images and scatter file, with two
changes, so one flash with SP Flash Tool leaves a player that starts
Sonora Pocket:

- Y2ROOT: /usr/bin/reborn is a link to Sonora Pocket, with Reborn kept
  beside it as /usr/bin/reborn.orig (what `sonora-pocket --front sonora`
  does on a player), and /etc/init.d/S91sonora-keys is the watcher that
  brings Sonora Pocket back from Reborn.
- Y2DATA: Sonora Pocket and its runtime are installed in
  /data/apps/sonora, as devices/y2/scripts/install.sh installs them.

With --restore it makes the restore package instead, for a player that
had Sonora Pocket and was then updated to that Y2Linux release by a
system update, which leaves Reborn in front. It holds only BOOTIMG and
Y2ROOT, Y2ROOT changed as above, and a scatter file that writes those two
and nothing else, as Y2Linux's own preserve-data profile does: the data
partition (music, settings, Wi-Fi, the radio firmware and Sonora Pocket
itself) is not touched. Build it from the same Y2Linux release a Sonora
Pocket release bundles (devices/y2/scripts/bundle-system.sh).

The images are changed with debugfs, so nothing needs root, and each is
checked with e2fsck afterward. Needs e2fsprogs (debugfs, e2fsck).
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
# devices/y2, with PLATFORM, and the top of the repository, with dist/.
DEVICE = HERE.parent
TOP = HERE.parents[2]
WORK = Path.home() / ".cache" / "sonora-pocket" / "firmware"
IMAGES = ["BOOTIMG.img", "RECOVERY.img", "Y2ROOT.img", "Y2DATA.img"]
SCATTER = "MT6582_Android_scatter.txt"
# The restore package's: the two partitions a system update writes, and
# nothing else (Y2Linux's own name for the profile).
RESTORE_SCATTER = "MT6582_preserve_data_scatter.txt"
RESTORE_IMAGES = ["BOOTIMG.img", "Y2ROOT.img"]
RESTORE_ROWS = {"BOOTIMG": "BOOTIMG.img", "ANDROID": "Y2ROOT.img"}
ROOT = "/data/apps/sonora"


def fail(message):
    sys.exit(f"make-firmware: {message}")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def platform(field):
    for line in (DEVICE / "PLATFORM").read_text().splitlines():
        if line.startswith(field + " "):
            return line.split()[1]
    fail(f"PLATFORM names no {field}")


def debugfs(image, commands):
    """Run debugfs commands on an image, writable; stop on any complaint."""
    with tempfile.NamedTemporaryFile("w", suffix=".debugfs", delete=False) as f:
        f.write("\n".join(commands) + "\n")
        script = f.name
    try:
        done = subprocess.run(["debugfs", "-w", "-f", script, str(image)], capture_output=True, text=True)
    finally:
        os.unlink(script)
    # debugfs exits 0 whatever happens; its complaints name the command.
    bad = [line for line in done.stderr.splitlines() if line and not line.startswith("debugfs ") and "Allocated inode" not in line]
    if done.returncode != 0 or bad:
        fail(f"debugfs on {image.name}:\n" + "\n".join(bad[:20]))


def read_file(image, path):
    done = subprocess.run(["debugfs", "-R", f"cat {path}", str(image)], capture_output=True, text=True)
    return done.stdout


def check(image):
    done = subprocess.run(["e2fsck", "-fn", str(image)], capture_output=True, text=True)
    if done.returncode != 0:
        fail(f"{image.name} does not check clean:\n{done.stdout[-2000:]}")


def quoted(path):
    if '"' in path or "\n" in path:
        fail(f"a file name debugfs cannot take: {path!r}")
    return f'"{path}"'


def owned(path, mode):
    """Root's, with this mode (type bits included)."""
    return [f"sif {quoted(path)} uid 0", f"sif {quoted(path)} gid 0", f"sif {quoted(path)} mode 0{mode:o}"]


def copy_tree(staging, inside):
    """debugfs commands that copy a directory tree into an image at `inside`."""
    commands = []
    for top, dirs, files in os.walk(staging):
        dirs.sort()
        rel = os.path.relpath(top, staging)
        here = inside if rel == "." else f"{inside}/{rel}"
        for name in dirs + sorted(files):
            source = os.path.join(top, name)
            target = f"{here}/{name}"
            info = os.lstat(source)
            if stat.S_ISLNK(info.st_mode):
                commands.append(f"symlink {quoted(target)} {quoted(os.readlink(source))}")
                commands += [f"sif {quoted(target)} uid 0", f"sif {quoted(target)} gid 0"]
            elif stat.S_ISDIR(info.st_mode):
                commands.append(f"mkdir {quoted(target)}")
                commands += owned(target, info.st_mode)
            elif stat.S_ISREG(info.st_mode):
                commands.append(f"write {quoted(source)} {quoted(target)}")
                commands += owned(target, info.st_mode)
            else:
                fail(f"not a file, folder or link: {source}")
    return commands


def restore_scatter(text):
    """The first-install scatter with only BOOTIMG and ANDROID (Y2ROOT)
    written, and no file named on any other row."""
    blocks = re.split(r"(?m)(?=^- partition_index: )", text)
    written = []
    for i in range(1, len(blocks)):
        name = re.search(r"partition_name: (\S+)", blocks[i]).group(1)
        file = RESTORE_ROWS.get(name, "NONE")
        blocks[i] = re.sub(r"(?m)^(\s*)file_name: .*$", lambda m: f"{m.group(1)}file_name: {file}", blocks[i])
        blocks[i] = re.sub(r"(?m)^(\s*)is_download: .*$", lambda m: f"{m.group(1)}is_download: {'true' if name in RESTORE_ROWS else 'false'}", blocks[i])
        if name in RESTORE_ROWS:
            written.append(name)
    if sorted(written) != sorted(RESTORE_ROWS):
        fail(f"the scatter file has no single BOOTIMG and ANDROID row (found {written})")
    return "".join(blocks)


def unpack_release(given, into):
    """The Y2Linux release's folder, unpacking its zip if that was given."""
    given = Path(given).expanduser()
    if given.is_file():
        with zipfile.ZipFile(given) as z:
            z.extractall(into)
        found = [p.parent for p in Path(into).rglob(SCATTER)]
        if len(found) != 1:
            fail(f"{given} holds no single {SCATTER}")
        return found[0]
    if not (given / SCATTER).is_file():
        fail(f"{given} is not a Y2Linux first-install release (no {SCATTER})")
    return given


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("release", help="Y2Linux first-install release: its folder or its zip")
    parser.add_argument("--untested", action="store_true", help="allow a Y2Linux release other than the one in PLATFORM")
    parser.add_argument("--out", default=str(TOP / "dist"), help="where the package goes (default dist/)")
    parser.add_argument("--restore", action="store_true", help="make the restore package: BOOTIMG and Y2ROOT only, keeping the player's data")
    args = parser.parse_args()

    for tool in ("debugfs", "e2fsck"):
        if shutil.which(tool) is None:
            fail(f"{tool} not found: install e2fsprogs")

    if args.restore:
        return restore(args)

    dist = TOP / "dist"
    manifest = json.loads((dist / "manifest-y2.json").read_text()) if (dist / "manifest-y2.json").is_file() else fail("no release for the Y2 in dist/: run scripts/build-release.sh y2")
    version = manifest["version"]
    runtime_id = manifest["runtime"]["id"]
    app_tar = dist / f"sonora-pocket-y2-app-{version}.tar.gz"
    runtime_tar = dist / f"sonora-pocket-y2-runtime-{runtime_id}.tar.gz"
    for path in (app_tar, runtime_tar):
        if not path.is_file():
            fail(f"{path.name} is missing from dist/")

    WORK.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=WORK) as scratch:
        scratch = Path(scratch)
        release = unpack_release(args.release, scratch / "release")

        # The release as Y2Linux published it.
        checked_release(release)

        name = f"Sonora-Pocket-Y2-{version.split('+')[0]}"
        package = scratch / name
        package.mkdir()
        for file in IMAGES + [SCATTER]:
            shutil.copyfile(release / file, package / file)
        root_img, data_img = package / "Y2ROOT.img", package / "Y2DATA.img"

        # A Y2Linux whose app contract this Sonora Pocket was not written for is
        # not packaged.
        versions = json.loads(read_file(root_img, "/etc/y2linux/versions.json") or "{}")
        api = int(platform("api"))
        if versions.get("platform_api_version") != api:
            fail(f"Y2Linux {versions.get('release_version')} has app contract {versions.get('platform_api_version')}; this Sonora Pocket was written for {api}")
        # Nor one it was not tested on: owners flash this package as it is.
        if versions.get("release_version") != platform("release") and not args.untested:
            fail(f"Y2Linux {versions.get('release_version')} is not the release in PLATFORM ({platform('release')}); test on it, move PLATFORM, or pass --untested")

        sonora_in_front(root_img)

        # The data: Sonora Pocket installed as install.sh lays it out.
        staging = scratch / "sonora"
        for sub in ("versions", "runtimes", "state", "logs", "data"):
            (staging / sub).mkdir(parents=True)
        with tarfile.open(runtime_tar) as t:
            t.extractall(staging / "runtimes" / runtime_id, filter="tar")
        with tarfile.open(app_tar) as t:
            t.extractall(staging / "versions" / version, filter="tar")
        if not os.access(staging / "versions" / version / "sonora-pocket", os.X_OK):
            fail("the app has no sonora-pocket")
        os.symlink(f"versions/{version}", staging / "current")
        # Private to root, as install.sh leaves them.
        for sub in ("", "versions", "runtimes", "state", "logs", "data"):
            os.chmod(staging / sub, 0o700)
        info = os.lstat(staging)
        debugfs(data_img, ["mkdir /apps/sonora", *owned("/apps/sonora", info.st_mode), *copy_tree(staging, "/apps/sonora")])

        check(root_img)
        check(data_img)

        # What is in the package, and where the sources of what is not
        # Sonora Pocket's are.
        (package / "SOURCES.txt").write_text(
            f"Sonora Pocket {version} for the Innioasis Y2: https://github.com/Bretteroo/SonoraPocket\n"
            f"Built on Y2Linux {versions.get('release_version')} (commit {versions.get('build_git_commit')}),\n"
            "whose release publishes the corresponding sources of every package in these images,\n"
            "and this Sonora Pocket release carries them beside this package:\n"
            "https://github.com/SchulzCode/Y2Linux/releases\n"
        )
        files = sorted(p.name for p in package.iterdir())
        (package / "SHA256SUMS").write_text("".join(f"{sha256(package / f)}  {f}\n" for f in files))

        out = Path(args.out)
        out.mkdir(parents=True, exist_ok=True)
        zipped = out / f"{name}.zip"
        with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            for f in sorted(package.iterdir()):
                z.write(f, f"{name}/{f.name}")
        print(f"{zipped} ({zipped.stat().st_size // (1 << 20)} MB)")


def sonora_in_front(root_img):
    """The system: Sonora Pocket is the app it starts, Reborn waits beside
    it. ln and unlink leave Reborn's link count as it was: one name added,
    one taken away."""
    debugfs(root_img, [
        "ln /usr/bin/reborn /usr/bin/reborn.orig",
        "unlink /usr/bin/reborn",
        f"symlink /usr/bin/reborn {ROOT}/current/sonora-pocket",
        "sif /usr/bin/reborn uid 0",
        "sif /usr/bin/reborn gid 0",
        f"write {quoted(str(HERE / 'S91sonora-keys'))} /etc/init.d/S91sonora-keys",
        *owned("/etc/init.d/S91sonora-keys", 0o100755),
    ])


def checked_release(release):
    """The Y2Linux release's files, checked against its SHA256SUMS."""
    sums = {}
    for line in (release / "SHA256SUMS").read_text().splitlines():
        digest, name = line.split(maxsplit=1)
        sums[name.lstrip("*")] = digest
    for name in IMAGES + [SCATTER]:
        if sums.get(name) != sha256(release / name):
            fail(f"{name} does not match the release's SHA256SUMS")


def restore(args):
    """The restore package: BOOTIMG and a Y2ROOT that starts Sonora Pocket,
    with a scatter file that writes those two only."""
    WORK.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=WORK) as scratch:
        scratch = Path(scratch)
        release = unpack_release(args.release, scratch / "release")
        checked_release(release)
        root_probe = release / "Y2ROOT.img"
        versions = json.loads(read_file(root_probe, "/etc/y2linux/versions.json") or "{}")
        api = int(platform("api"))
        if versions.get("platform_api_version") != api:
            fail(f"Y2Linux {versions.get('release_version')} has app contract {versions.get('platform_api_version')}; this Sonora Pocket was written for {api}")
        if versions.get("release_version") != platform("release") and not args.untested:
            fail(f"Y2Linux {versions.get('release_version')} is not the release in PLATFORM ({platform('release')}); test on it, move PLATFORM, or pass --untested")
        y2linux = versions.get("release_version", "unknown")

        name = f"Sonora-Pocket-Y2-restore-{y2linux}"
        package = scratch / name
        package.mkdir()
        for file in RESTORE_IMAGES:
            shutil.copyfile(release / file, package / file)
        (package / RESTORE_SCATTER).write_text(restore_scatter((release / SCATTER).read_text()))
        root_img = package / "Y2ROOT.img"
        sonora_in_front(root_img)
        check(root_img)

        (package / "README.txt").write_text(
            f"Sonora Pocket restore package for the Innioasis Y2 on Y2Linux {y2linux}.\n\n"
            "For a player that had Sonora Pocket and now starts Reborn after a system update.\n"
            "It writes the boot image and the system, and keeps everything on the player's\n"
            "storage: music, settings, Wi-Fi and Sonora Pocket itself.\n\n"
            f"In SP Flash Tool choose Download Only and load {RESTORE_SCATTER} from this folder.\n"
            "Exactly two rows are ticked: BOOTIMG and ANDROID. Never tick any other row.\n"
        )
        (package / "SOURCES.txt").write_text(
            f"Built on Y2Linux {y2linux} (commit {versions.get('build_git_commit')}),\n"
            "whose release publishes the corresponding sources of every package in these images:\n"
            "https://github.com/SchulzCode/Y2Linux/releases\n"
            "Sonora Pocket: https://github.com/Bretteroo/SonoraPocket\n"
        )
        files = sorted(p.name for p in package.iterdir())
        (package / "SHA256SUMS").write_text("".join(f"{sha256(package / f)}  {f}\n" for f in files))

        out = Path(args.out)
        out.mkdir(parents=True, exist_ok=True)
        zipped = out / f"{name}.zip"
        with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            for f in sorted(package.iterdir()):
                z.write(f, f"{name}/{f.name}")
        print(f"{zipped} ({zipped.stat().st_size // (1 << 20)} MB)")


if __name__ == "__main__":
    main()
