#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Make the package an owner flashes to go from a stock Y2 to Sonora Pocket.

    devices/y2/scripts/make-firmware.py Y2LINUX_RELEASE [--out DIR]

Y2LINUX_RELEASE is Y2Linux's first-install release, unpacked (the folder
with MT6582_Android_scatter.txt) or as its zip. The Sonora Pocket release
is the Y2's in dist/ (scripts/build-release.sh y2).

The package is that release's four images and scatter file, with these
changes, so one flash with SP Flash Tool leaves a player that starts
Sonora Pocket:

- Y2ROOT: /usr/bin/reborn is a link to Sonora Pocket, with Reborn kept
  beside it as /usr/bin/reborn.orig (what `sonora-pocket --front sonora`
  does on a player), and /etc/init.d/S91sonora-keys is the watcher that
  brings Sonora Pocket back from Reborn.
- The boot splash, in BOOTIMG's ramdisk (/sbin/reborn-splash) and in
  Y2ROOT (/usr/libexec/reborn-splash), is Sonora Pocket's load screen
  (devices/y2/splash, built by devices/y2/scripts/build-splash.sh), and
  /etc/init.d/S01sonora-version tells it the app's version.
  /etc/init.d/S45sonora-backend starts Sonora's backend while the radio
  is readied, so that it has loaded when the app comes to the screen.
- Y2DATA: Sonora Pocket and its runtime are installed in
  /data/apps/sonora, as scripts/install.sh y2 installs them.

With --restore it makes the restore package instead, for a player that
had Sonora Pocket and was then updated to that Y2Linux release by a
system update, which leaves Reborn in front. It holds only BOOTIMG and
Y2ROOT, Y2ROOT changed as above, and a scatter file that writes those two
and nothing else, as Y2Linux's own preserve-data profile does: the data
partition (music, settings, Wi-Fi, the radio firmware and Sonora Pocket
itself) is not touched. Build it from the same Y2Linux release a Sonora
Pocket release bundles (devices/y2/scripts/bundle-system.sh).

The images are changed with debugfs, so nothing needs root, and each is
checked with e2fsck afterward. Needs e2fsprogs (debugfs, e2fsck). The
boot image's ramdisk is unpacked, the splash put in it, and packed again
as it was (gzip, MediaTek's ramdisk header, the boot image's checksum).
"""

import argparse
import gzip
import hashlib
import json
import os
import re
import shutil
import stat
import struct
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
SPLASH = TOP / "target" / "y2-splash" / "reborn-splash"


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

        splash = the_splash()
        sonora_in_front(root_img, splash)
        splash_in_boot(package / "BOOTIMG.img", splash)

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

        # The licenses go where an owner sees them without a player: beside
        # the images, as well as in the app's folder on the player.
        for notice in ("LICENSE", "THIRD-PARTY-NOTICES.md", "THIRD-PARTY-LICENSES.txt"):
            shutil.copy(staging / "versions" / version / notice, package / notice)
        # What is in the package, and where the sources of what is not
        # Sonora Pocket's are.
        (package / "SOURCES.txt").write_text(
            f"Sonora Pocket {version} for the Innioasis Y2: https://github.com/Bretteroo/SonoraPocket\n"
            f"Built on Y2Linux {versions.get('release_version')} (commit {versions.get('build_git_commit')}),\n"
            "whose release publishes the corresponding sources of every package in these images\n"
            "(the Linux archive and the three Y2Linux-sources archives):\n"
            "https://github.com/SchulzCode/Y2Linux/releases (the release of that version)\n"
            "The boot splash is Y2Linux's (MIT), changed to show Sonora Pocket's load screen;\n"
            "its source is devices/y2/splash in the Sonora Pocket repository.\n"
        )
        # The same images put Sonora Pocket back in front after a system
        # update: a second scatter file writes the boot image and the
        # system only, and keeps the player's data.
        (package / RESTORE_SCATTER).write_text(restore_scatter((release / SCATTER).read_text()))
        (package / "RESTORE.txt").write_text(
            "After a Y2Linux system update the player starts Reborn again. To put Sonora Pocket\n"
            "back in front without erasing anything (music, settings, Wi-Fi and Sonora Pocket\n"
            f"itself stay), choose Download Only in SP Flash Tool and load {RESTORE_SCATTER}\n"
            f"from this folder instead of {SCATTER}.\n"
            "Exactly two rows are ticked: BOOTIMG and ANDROID. Never tick any other row.\n"
            f"Use it only on a player whose system is Y2Linux {versions.get('release_version')}, the one in this package.\n"
        )
        files = sorted(p.name for p in package.iterdir())
        (package / "SHA256SUMS").write_text("".join(f"{sha256(package / f)}  {f}\n" for f in files))

        # One file is the whole release, published under the tag
        # v<version>. A player's updater reads its update out of it: the
        # signed manifest and the two archives lie in update/, kept as they
        # are (not compressed), so each can be fetched by itself as a
        # stretch of the package.
        out = Path(args.out)
        out.mkdir(parents=True, exist_ok=True)
        zipped = out / f"{name}.zip"
        with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            for f in sorted(package.iterdir()):
                z.write(f, f"{name}/{f.name}")
            for f in (dist / "manifest-y2.json", app_tar, runtime_tar):
                z.write(f, f"{name}/update/{f.name}", compress_type=zipfile.ZIP_STORED)
        if zipped.stat().st_size >= 1 << 32:
            fail("the package is past four gigabytes, which the updater does not read")
        print(f"{zipped} ({zipped.stat().st_size // (1 << 20)} MB)")


def sonora_in_front(root_img, splash):
    """The system: Sonora Pocket is the app it starts, Reborn waits beside
    it. ln and unlink leave Reborn's link count as it was: one name added,
    one taken away. Its boot splash is Sonora Pocket's, told the version."""
    debugfs(root_img, [
        "ln /usr/bin/reborn /usr/bin/reborn.orig",
        "unlink /usr/bin/reborn",
        f"symlink /usr/bin/reborn {ROOT}/current/sonora-pocket",
        "sif /usr/bin/reborn uid 0",
        "sif /usr/bin/reborn gid 0",
        f"write {quoted(str(HERE / 'S91sonora-keys'))} /etc/init.d/S91sonora-keys",
        *owned("/etc/init.d/S91sonora-keys", 0o100755),
        f"write {quoted(str(HERE / 'S01sonora-version'))} /etc/init.d/S01sonora-version",
        *owned("/etc/init.d/S01sonora-version", 0o100755),
        f"write {quoted(str(HERE / 'S45sonora-backend'))} /etc/init.d/S45sonora-backend",
        *owned("/etc/init.d/S45sonora-backend", 0o100755),
        "rm /usr/libexec/reborn-splash",
        f"write {quoted(str(splash))} /usr/libexec/reborn-splash",
        *owned("/usr/libexec/reborn-splash", 0o100755),
    ])


def the_splash():
    """The built splash, or a stop that says how to build it."""
    if not SPLASH.is_file():
        fail(f"no boot splash at {SPLASH.relative_to(TOP)}: run devices/y2/scripts/build-splash.sh")
    return SPLASH


def splash_in_boot(boot_img, splash):
    """Put `splash` in the boot image's ramdisk as /sbin/reborn-splash.

    The boot image is Android's, version 0: a page of header, then the
    kernel, the ramdisk and the second stage, each from a page. The ramdisk
    is MediaTek's: a 512-byte header (magic, size, name ROOTFS) before a
    gzipped newc cpio archive. Only the splash's entry changes; the header's
    sizes and its checksum (SHA-1 of each part and its size, as mkbootimg
    makes it) follow, and the image is padded to the length it had."""
    image = bytearray(boot_img.read_bytes())
    if image[:8] != b"ANDROID!":
        fail(f"{boot_img.name} is not an Android boot image")
    kernel_size, _, ramdisk_size, _, second_size, _, _, page, version = struct.unpack_from("<9I", image, 8)
    if version != 0:
        fail(f"{boot_img.name} has boot image header version {version}, not 0")
    pages = lambda n: (n + page - 1) // page * page
    kernel = bytes(image[page:page + kernel_size])
    at = page + pages(kernel_size)
    ramdisk = bytes(image[at:at + ramdisk_size])
    second = bytes(image[at + pages(ramdisk_size):at + pages(ramdisk_size) + second_size])
    magic, size = struct.unpack_from("<II", ramdisk, 0)
    if magic != 0x58881688 or size != len(ramdisk) - 512 or not ramdisk[8:14] == b"ROOTFS":
        fail(f"{boot_img.name}'s ramdisk has no MediaTek ROOTFS header")
    archive = cpio_replaced(gzip.decompress(ramdisk[512:]), "sbin/reborn-splash", splash.read_bytes())
    packed = gzip.compress(archive, compresslevel=9, mtime=0)
    mtk = bytearray(ramdisk[:512])
    struct.pack_into("<I", mtk, 4, len(packed))
    ramdisk = bytes(mtk) + packed
    checksum = hashlib.sha1()
    for part in (kernel, ramdisk, second):
        checksum.update(part)
        checksum.update(struct.pack("<I", len(part)))
    header = bytearray(image[:page])
    struct.pack_into("<I", header, 16, len(ramdisk))
    header[576:608] = checksum.digest().ljust(32, b"\0")
    out = bytes(header) + kernel.ljust(pages(len(kernel)), b"\0") + ramdisk.ljust(pages(len(ramdisk)), b"\0") + second.ljust(pages(len(second)), b"\0")
    boot_img.write_bytes(out.ljust(len(image), b"\0"))


def cpio_replaced(archive, name, data):
    """A newc cpio archive with the file `name`'s contents replaced, every
    other byte as it was."""
    out = bytearray()
    at = 0
    found = False
    while True:
        if archive[at:at + 6] != b"070701":
            fail("the boot image's ramdisk is not a newc cpio archive")
        fields = [int(archive[at + 6 + 8 * i:at + 14 + 8 * i], 16) for i in range(13)]
        size, name_size = fields[6], fields[11]
        name_end = at + 110 + name_size
        entry_name = archive[at + 110:name_end - 1].decode()
        data_at = (name_end + 3) & ~3
        data_end = (data_at + size + 3) & ~3
        if entry_name == name:
            found = True
            header = bytearray(archive[at:data_at])
            header[6 + 8 * 6:14 + 8 * 6] = b"%08X" % len(data)
            out += header + data + b"\0" * (-len(data) % 4)
        else:
            out += archive[at:data_end]
        at = data_end
        if entry_name == "TRAILER!!!":
            out += archive[at:]
            break
    if not found:
        fail(f"the boot image's ramdisk has no {name}")
    return bytes(out)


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
        splash = the_splash()
        sonora_in_front(root_img, splash)
        splash_in_boot(package / "BOOTIMG.img", splash)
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
