#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Make the package an owner flashes to go from a stock Y2 to Sonora Pocket.

    devices/y2/scripts/make-firmware.py Y2LINUX_RELEASE [--out DIR]
    devices/y2/scripts/make-firmware.py Y2LINUX_RELEASE --update DIR

Y2LINUX_RELEASE is Y2Linux's first-install release, unpacked (the folder
with MT6582_Android_scatter.txt) or as its zip. The Sonora Pocket release
is the Y2's in dist/ (scripts/build-release.sh y2).

The package is that release's four images, its two scatter files and its
manifest.json, with these changes, so one flash with SP Flash Tool leaves a
player that starts Sonora Pocket:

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
- Y2ROOT has the same release's archives in /usr/share/sonora-pocket. A
  player that keeps its data has an older Sonora Pocket in it, or none, and
  /etc/init.d/S05sonora-install puts this one there on its first start.
- manifest.json: each image's size and SHA-256 are those of the images in
  the package. The rest is Y2Linux's: installers read the partitions'
  addresses from it.

The second scatter file, MT6582_preserve_data_scatter.txt, writes BOOTIMG
and ANDROID only, which updates the system and Sonora Pocket of a player from
a computer and keeps its data.

With --update it makes an update of the system for a player to install by
itself (flash-system.sh): the two images, and a recovery image that puts them
on the player and shows Sonora Pocket's screen while it does, as a signed
update for the installer in Y2Linux's recovery system. The release can be the
package made here, too. Only then does it bring a Sonora Pocket.

The images are changed with debugfs, so nothing needs root, and each is
checked with e2fsck afterward. Needs e2fsprogs (debugfs, e2fsck), and
openssl for an update.
"""

import argparse
import gzip
import hashlib
import json
import mmap
import os
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
# devices/y2, with PLATFORM, and the top of the repository, with dist/.
DEVICE = HERE.parent
TOP = HERE.parents[2]
WORK = Path.home() / ".cache" / "sonora-pocket" / "firmware"
IMAGES = ["BOOTIMG.img", "RECOVERY.img", "Y2ROOT.img", "Y2DATA.img"]
SCATTER = "MT6582_Android_scatter.txt"
PRESERVE_SCATTER = "MT6582_preserve_data_scatter.txt"
RELEASE_MANIFEST = "manifest.json"
ROOT = "/data/apps/sonora"
# The release a system comes with, for S05sonora-install.
CARRIED = "/usr/share/sonora-pocket"
SPLASH = TOP / "target" / "y2-splash"
# In the package made here, and in no release of Y2Linux's.
SOURCES = "SOURCES.txt"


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
    parser.add_argument("--update", metavar="DIR", help="instead of the package, make an update for the player to install by itself, in DIR")
    args = parser.parse_args()

    for tool in ("debugfs", "e2fsck", "openssl"):
        if shutil.which(tool) is None and (args.update or tool != "openssl"):
            fail(f"{tool} not found: install {'openssl' if tool == 'openssl' else 'e2fsprogs'}")
    if args.update and Path(args.update).exists():
        fail(f"{args.update} is there already")
    app = None if args.update else the_app()

    WORK.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=WORK) as scratch:
        scratch = Path(scratch)
        release = unpack_release(args.release, scratch / "release")

        # The release as it was published.
        checked_release(release)

        # A Y2Linux whose app contract this Sonora Pocket was not written for is
        # not packaged.
        versions = json.loads(read_file(release / "Y2ROOT.img", "/etc/y2linux/versions.json") or "{}")
        api = int(platform("api"))
        if versions.get("platform_api_version") != api:
            fail(f"Y2Linux {versions.get('release_version')} has app contract {versions.get('platform_api_version')}; this Sonora Pocket was written for {api}")
        # Nor one it was not tested on: owners flash this package as it is.
        if versions.get("release_version") != platform("release") and not args.untested:
            fail(f"Y2Linux {versions.get('release_version')} is not the release in PLATFORM ({platform('release')}); test on it, move PLATFORM, or pass --untested")

        if args.update:
            make_update(release, versions, scratch, Path(args.update))
        else:
            make_package(release, versions, app, scratch, Path(args.out))


def the_app():
    """The Y2's release in dist/: its version, its runtime's name, and the
    archives of both."""
    dist = TOP / "dist"
    manifest = json.loads((dist / "manifest-y2.json").read_text()) if (dist / "manifest-y2.json").is_file() else fail("no release for the Y2 in dist/: run scripts/build-release.sh y2")
    version = manifest["version"]
    runtime_id = manifest["runtime"]["id"]
    app_tar = dist / f"sonora-pocket-y2-app-{version}.tar.gz"
    runtime_tar = dist / f"sonora-pocket-y2-runtime-{runtime_id}.tar.gz"
    for path in (app_tar, runtime_tar):
        if not path.is_file():
            fail(f"{path.name} is missing from dist/")
    return version, runtime_id, app_tar, runtime_tar


def make_package(release, versions, app, scratch, out):
    """The package owners flash, as OUT/sonora-pocket-y2-VERSION.zip."""
    version, runtime_id, app_tar, runtime_tar = app
    if (release / SOURCES).is_file():
        fail("that release is a package made here, not one of Y2Linux's")
    name = f"sonora-pocket-y2-{version.split('+')[0]}"
    package = scratch / name
    package.mkdir()
    for file in IMAGES + [SCATTER, PRESERVE_SCATTER, RELEASE_MANIFEST]:
        shutil.copyfile(release / file, package / file)
    our_system(package)
    carry(package / "Y2ROOT.img", app, scratch / "carried")

    # The data: Sonora Pocket installed as install.sh lays it out.
    data_img = package / "Y2DATA.img"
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
    check(data_img)
    describe_images(package)

    # The licenses go where an owner sees them without a player: beside
    # the images, as well as in the app's folder on the player.
    for notice in ("LICENSE", "THIRD-PARTY-NOTICES.md", "THIRD-PARTY-LICENSES.txt"):
        shutil.copy(staging / "versions" / version / notice, package / notice)
    # What is in the package, and where the sources of what is not
    # Sonora Pocket's are.
    (package / SOURCES).write_text(
        f"Sonora Pocket {version} for the Innioasis Y2: https://github.com/Bretteroo/SonoraPocket\n"
        f"Built on Y2Linux {versions.get('release_version')} (commit {versions.get('build_git_commit')}),\n"
        "whose release publishes the corresponding sources of every package in these images\n"
        "(the Linux archive and the three Y2Linux-sources archives):\n"
        "https://github.com/SchulzCode/Y2Linux/releases (the release of that version)\n"
        "The boot splash is Y2Linux's (MIT), changed to show Sonora Pocket's load screen;\n"
        "its source is devices/y2/splash in the Sonora Pocket repository.\n"
    )
    files = sorted(p.name for p in package.iterdir())
    (package / "SHA256SUMS").write_text("".join(f"{sha256(package / f)}  {f}\n" for f in files))

    # The package owners flash, published under the tag v<version>
    # beside the update players install from (build-release.sh makes
    # that one).
    out.mkdir(parents=True, exist_ok=True)
    zipped = out / f"{name}.zip"
    with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        for f in sorted(package.iterdir()):
            z.write(f, f"{name}/{f.name}")
    print(f"{zipped} ({zipped.stat().st_size // (1 << 20)} MB)")


def make_update(release, versions, scratch, out):
    """The upgrade as an update for the installer in Y2Linux's recovery
    system, in the form its docs/architecture/platform-ota-v2.md has.

    An installer takes only what is signed with a key it knows. The key for
    this is made here, signs this one update, and is gone. The recovery
    image, which comes with the update, knows it beside Y2Linux's own keys,
    and trust.json is the same list for the system that takes the update
    in."""
    package = scratch / "update"
    package.mkdir()
    for file in ("BOOTIMG.img", "RECOVERY.img", "Y2ROOT.img"):
        shutil.copyfile(release / file, package / file)
    if not (release / SOURCES).is_file():
        our_system(package)

    def openssl(*args):
        return subprocess.run(["openssl", *map(str, args)], check=True, capture_output=True).stdout

    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=scratch) as private:
        key = Path(private) / "key.pem"
        openssl("genpkey", "-algorithm", "ed25519", "-out", key)
        public = openssl("pkey", "-in", key, "-pubout", "-outform", "DER")[-32:].hex()

        recovery = BootImage(package / "RECOVERY.img", b"RECOVERY")
        trust = json.loads(recovery.read("etc/y2linux/update-trust.json"))
        fits = json.loads(recovery.read("etc/y2linux/update-compat.json"))
        name = "sonora-pocket-once"
        # Of the kind that may go back to an older release, or put the same
        # one on again.
        trust["keys"].append({
            "id": name, "purpose": "development", "status": "active", "public_key_hex": public,
            "minimum_sequence": 1, "maximum_sequence": 2**31 - 1, "allow_downgrade": True,
        })
        trust = json.dumps(trust, indent=2).encode() + b"\n"
        recovery.replace("etc/y2linux/update-trust.json", trust)
        recovery.replace("sbin/y2-recovery-ui", built("y2-recovery-ui"))
        recovery.save()

        manifest = {field: fits[field] for field in ("product", "hardware_revision", "rootfs_contract", "layout_schema", "data_schema", "recovery_api")}
        manifest |= {
            "schema": 2,
            "release_version": versions["release_version"],
            "sequence": versions["update_sequence"],
            "minimum_sequence": 0,
            "kernel": versions["kernel_version"],
            "rootfs_version": versions["rootfs_version"],
            "reborn_database_schema": 1,
            "y2linux_commit": versions["build_git_commit"],
            "reborn_commit": versions["reborn_source_commit"],
            "reborn_version": versions["reborn_version"],
            "notes": "",
            "key_id": name,
            "signature_format": "Ed25519-detached-manifest.sig",
            "allow_downgrade": True,
            "rollback_allowed": True,
            "payloads": {
                "rootfs": packed(package / "Y2ROOT.img", out / "rootfs.ext4.gz"),
                "bootimg": packed(package / "BOOTIMG.img", out / "bootimg.img.gz"),
                "recovery": packed(package / "RECOVERY.img", out / "recovery.img.gz"),
            },
        }
        (out / "manifest.json").write_text(json.dumps(manifest, sort_keys=True, separators=(",", ":")))
        openssl("pkeyutl", "-sign", "-inkey", key, "-rawin", "-in", out / "manifest.json", "-out", out / "manifest.sig")
    (out / "trust.json").write_bytes(trust)
    print(f"{out} ({sum(f.stat().st_size for f in out.iterdir()) // (1 << 20)} MB)")


def packed(image, out):
    """An image as a payload of an update: compressed to `out`, with what
    the manifest says of it.

    It is one gzip member of blocks that can each be unpacked without the
    others, whose lengths the manifest gives, so that the player does it on
    all its cores."""
    block = 1 << 20
    size = image.stat().st_size

    def deflated(at):
        z = zlib.compressobj(6, zlib.DEFLATED, -15)
        return z.compress(raw[at:at + block]) + z.flush(zlib.Z_FINISH if at + block >= size else zlib.Z_FULL_FLUSH)

    with open(image, "rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as raw:
        with ThreadPoolExecutor() as pool:
            blocks = list(pool.map(deflated, range(0, size, block)))
        crc, digest = zlib.crc32(raw), hashlib.sha256(raw).hexdigest()
    with open(out, "wb") as f:
        f.write(b"\x1f\x8b\x08\0\0\0\0\0\0\x03")
        f.writelines(blocks)
        f.write(struct.pack("<2I", crc, size))
    return {
        "name": out.name, "encoding": "gzip", "bytes": out.stat().st_size, "sha256": sha256(out),
        "raw_bytes": size, "raw_sha256": digest, "raw_crc32": crc,
        "segment_bytes": block, "segments": [len(b) for b in blocks],
    }


def describe_images(package):
    """Y2Linux's manifest.json, telling the size and SHA-256 of the images
    in the package rather than of Y2Linux's own."""
    path = package / RELEASE_MANIFEST
    data = json.loads(path.read_text())
    if not str(data.get("schema", "")).startswith("org.schulzcode.y2linux.release"):
        fail(f"{RELEASE_MANIFEST} is not a Y2Linux release manifest")
    payloads = data.get("payloads") or fail(f"{RELEASE_MANIFEST} lists no images")
    for payload in payloads:
        for key in ("raw", "spft"):
            entry = payload.get(key)
            if not entry:
                continue
            image = package / entry["file"]
            if not image.is_file():
                fail(f"{RELEASE_MANIFEST} names {entry['file']}, which is not in the package")
            size = image.stat().st_size
            if size > payload.get("maximum_size_bytes", size):
                fail(f"{entry['file']} is {size} bytes, more than {payload['target_partition']} holds")
            entry["size_bytes"] = size
            entry["sha256"] = sha256(image)
    path.write_text(json.dumps(data, indent=2) + "\n")


def our_system(package):
    """Sonora Pocket in front in the system image, and its splash in that
    and in the boot image."""
    splash = SPLASH / "reborn-splash"
    splash_bytes = built(splash.name)
    sonora_in_front(package / "Y2ROOT.img", splash)
    check(package / "Y2ROOT.img")
    boot = BootImage(package / "BOOTIMG.img", b"ROOTFS")
    boot.replace("sbin/reborn-splash", splash_bytes)
    boot.save()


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


def carry(root_img, app, scratch):
    """The release in the system itself, for a player that keeps its data:
    /etc/init.d/S05sonora-install puts it there if it has an older one."""
    version, runtime_id, app_tar, runtime_tar = app
    archives = {"app.tar.gz": app_tar, "runtime.tar.gz": runtime_tar}
    scratch.mkdir()
    notes = {
        "VERSION": version,
        "RUNTIME": runtime_id,
        # What each takes once it is unpacked, in KB.
        "SIZES": " ".join(str(unpacked_kb(path)) for path in archives.values()),
        "SHA256SUMS": "\n".join(f"{sha256(path)}  {name}" for name, path in archives.items()),
    }
    for name, text in notes.items():
        (scratch / name).write_text(text + "\n")
    commands = [f"mkdir {CARRIED}", *owned(CARRIED, 0o040755)]
    for name, path in {**archives, **{name: scratch / name for name in notes}}.items():
        commands += [f"write {quoted(str(path))} {CARRIED}/{name}", *owned(f"{CARRIED}/{name}", 0o100644)]
    script = "/etc/init.d/S05sonora-install"
    commands += [f"write {quoted(str(HERE / 'S05sonora-install'))} {script}", *owned(script, 0o100755)]
    debugfs(root_img, commands)
    check(root_img)


def unpacked_kb(archive):
    """The room an archive's files and folders take in blocks of 4 KB."""
    with tarfile.open(archive) as t:
        return sum(4 * max(1, -(-entry.size // 4096)) for entry in t if entry.isreg() or entry.isdir())


def built(name):
    """A program of devices/y2/splash, or a stop that says how to build it."""
    path = SPLASH / name
    if not path.is_file():
        fail(f"no {path.relative_to(TOP)}: run devices/y2/scripts/build-splash.sh")
    return path.read_bytes()


class BootImage:
    """A boot image of the player's, to change files in its ramdisk.

    It is Android's, version 0: a page of header, then the kernel, the
    ramdisk and the second stage, each from a page. The ramdisk is
    MediaTek's: a 512-byte header (magic, size, `label`) before a gzipped
    newc cpio archive. The kernel ends in its device tree, which says where
    in memory the ramdisk begins and ends, and it reads no further than
    that, so the end moves with the ramdisk's size. The header's sizes and
    its checksum (SHA-1 of each part and its size, as mkbootimg makes it)
    follow, and the image is padded to the length it had."""

    def __init__(self, path, label):
        self.path = path
        image = path.read_bytes()
        if image[:8] != b"ANDROID!":
            fail(f"{path.name} is not an Android boot image")
        kernel_size, _, ramdisk_size, _, second_size, _, _, self.page, version = struct.unpack_from("<9I", image, 8)
        if version != 0:
            fail(f"{path.name} has boot image header version {version}, not 0")
        self.length = len(image)
        self.header = bytearray(image[:self.page])
        at = self.page
        self.kernel = bytearray(image[at:at + kernel_size])
        at += len(self.paged(self.kernel))
        ramdisk = image[at:at + ramdisk_size]
        at += len(self.paged(ramdisk))
        self.second = image[at:at + second_size]
        magic, size = struct.unpack_from("<II", ramdisk, 0)
        if magic != 0x58881688 or size != len(ramdisk) - 512 or ramdisk[8:40] != label.ljust(32, b"\0"):
            fail(f"{path.name}'s ramdisk has no MediaTek {label.decode()} header")
        self.ramdisk_header = bytearray(ramdisk[:512])
        self.archive = gzip.decompress(ramdisk[512:])
        start, self.end_at = self.ramdisk_in_tree()
        self.start, = struct.unpack_from(">I", self.kernel, start)
        end, = struct.unpack_from(">I", self.kernel, self.end_at)
        if end - self.start != size:
            fail(f"{path.name}'s device tree has a ramdisk of {end - self.start} bytes, and there are {size}")

    def paged(self, part):
        return bytes(part).ljust(-(-len(part) // self.page) * self.page, b"\0")

    def ramdisk_in_tree(self):
        """Where in the kernel its device tree has the ramdisk's beginning
        and end: a flattened tree, as the Devicetree Specification has it."""
        at = self.kernel.rfind(b"\xd0\x0d\xfe\xed")
        if at >= 0:
            total, nodes, names = struct.unpack_from(">3I", self.kernel, at + 4)
            tree = bytes(self.kernel[at:at + total])
            places, here = {}, nodes
            while len(tree) == total:
                token, = struct.unpack_from(">I", tree, here)
                here += 4
                if token == 1:
                    here = (tree.index(0, here) + 4) & ~3
                elif token == 3:
                    size, name = struct.unpack_from(">2I", tree, here)
                    if size == 4:
                        places[tree[names + name:tree.index(0, names + name)]] = at + here + 8
                    here += 8 + ((size + 3) & ~3)
                elif token not in (2, 4):
                    break
            if b"linux,initrd-start" in places and b"linux,initrd-end" in places:
                return places[b"linux,initrd-start"], places[b"linux,initrd-end"]
        fail(f"{self.path.name}'s kernel has no device tree with a ramdisk in it")

    def files(self):
        """The archive's entries: name, where the entry begins, where its
        contents do, their size, and where the next entry begins."""
        at, name = 0, None
        while name != "TRAILER!!!":
            if self.archive[at:at + 6] != b"070701":
                fail(f"{self.path.name}'s ramdisk is not a newc cpio archive")
            fields = [int(self.archive[at + 6 + 8 * i:at + 14 + 8 * i], 16) for i in range(13)]
            size, name_end = fields[6], at + 110 + fields[11]
            name = self.archive[at + 110:name_end - 1].decode()
            begins = (name_end + 3) & ~3
            after = (begins + size + 3) & ~3
            yield name, at, begins, size, after
            at = after

    def find(self, name):
        for entry in self.files():
            if entry[0] == name:
                return entry[1:]
        fail(f"{self.path.name}'s ramdisk has no {name}")

    def read(self, name):
        _, begins, size, _ = self.find(name)
        return self.archive[begins:begins + size]

    def replace(self, name, data):
        """Give a file other contents, every other byte as it was."""
        at, begins, _, after = self.find(name)
        entry = bytearray(self.archive[at:begins])
        entry[54:62] = b"%08X" % len(data)
        self.archive = self.archive[:at] + entry + data + b"\0" * (-len(data) % 4) + self.archive[after:]

    def save(self):
        packed = gzip.compress(self.archive, compresslevel=9, mtime=0)
        struct.pack_into("<I", self.ramdisk_header, 4, len(packed))
        ramdisk = bytes(self.ramdisk_header) + packed
        struct.pack_into(">I", self.kernel, self.end_at, self.start + len(packed))
        struct.pack_into("<I", self.header, 16, len(ramdisk))
        checksum = hashlib.sha1()
        for part in (self.kernel, ramdisk, self.second):
            checksum.update(part)
            checksum.update(struct.pack("<I", len(part)))
        self.header[576:608] = checksum.digest().ljust(32, b"\0")
        image = bytes(self.header) + b"".join(map(self.paged, (self.kernel, ramdisk, self.second)))
        self.path.write_bytes(image.ljust(self.length, b"\0"))


def checked_release(release):
    """The Y2Linux release's files, checked against its SHA256SUMS."""
    sums = {}
    for line in (release / "SHA256SUMS").read_text().splitlines():
        digest, name = line.split(maxsplit=1)
        sums[name.lstrip("*")] = digest
    for name in IMAGES + [SCATTER, PRESERVE_SCATTER, RELEASE_MANIFEST]:
        if sums.get(name) != sha256(release / name):
            fail(f"{name} does not match the release's SHA256SUMS")


if __name__ == "__main__":
    main()
