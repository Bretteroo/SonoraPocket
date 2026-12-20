# Working on Sonora Pocket with a Y2

For owners, [INSTALL.md](INSTALL.md) is the whole install. This page is for working on the app with a Y2: reaching the player over SSH, installing builds by hand and over Wi-Fi, and the owners' package. Setting up, building, and a signing key for builds of your own are in [docs/DEVELOPING.md](../../docs/DEVELOPING.md). The owners' package also needs e2fsprogs.

## SSH to the player

Y2Linux allows SSH only to a key built into its data image, and the public release image has none. Make a key, then a data image with it:

```
ssh-keygen -t ed25519 -f ~/.ssh/y2linux_ed25519
git clone https://github.com/SchulzCode/Y2Linux
cd Y2Linux
python3 tools/production/first_owner.py --help
```

With Y2Linux 1.0 Beta 9.3.69 that tool refused the public first-install package. Calling its two functions directly made a working image:

```
python3 -c "
from pathlib import Path
from tools.production.first_owner import make_seed
from tools.production.owner_data import public_key, validate_seed
key = public_key(Path.home() / '.ssh/y2linux_ed25519.pub')
image = Path('Y2DATA.img')
make_seed(image, key); validate_seed(image, key)
"
```

Flash it to the USRDATA row with SP Flash Tool (Download Only). That erases the player's data partition, Sonora Pocket included if it was installed from the owners' package, so install it afterward with `scripts/install.sh y2 --boot`.

Plugged in and awake, the player is a USB network adapter at `10.42.0.1`. Give the computer's new interface `10.42.0.2`:

```
ip -br link
sudo ip address add 10.42.0.2/24 dev <interface>
export Y2_SSH="ssh -i $HOME/.ssh/y2linux_ed25519 -o BatchMode=yes root@10.42.0.1"
```

The interface is new each time the cable goes in. SSH works only over USB and only while the player is awake; if a command hangs, press a key on the player.

## The runtime

A release's runtime is python-build-standalone's CPython for 32-bit ARM with the packages in `devices/y2/requirements.txt`, and Pillow, which `scripts/build-pillow.sh` cross-builds (no published build of it loads on Y2Linux): zlib and libjpeg-turbo as static libraries, then Pillow with only JPEG and PNG, against the player's Python headers. It needs `cmake` and `make`, and keeps its downloads and build in `~/.cache/sonora-pocket/pillow-build`. The release build then compiles the backend, the packages and the standard library to bytecode with the same CPython for this computer (`HOST_PY_FILE` in `device.env`), so that the player never compiles them: loading the backend takes about 7 seconds with bytecode and 24 without. Change `RUNTIME_ID` whenever any of this changes.

## Headphones and FM radio

The codec's plug detector reports wired headphones two ways: as the switch `SW_HEADPHONE_INSERT` of the input device "Y2Audio Headphone", and as `/sys/bus/i2c/devices/*-0030/y2_hp/jack`, whose `state=` is 1 with a plug in, 0 with none and -1 before it has looked. It looks only while the codec is powered (the screen on, or a stream open), so a plug moved with the screen off shows when the screen comes on. `Y2Jack` in `src/sound.rs` reads both; the runtime watches the switch (`runtime/src/jack.rs`) and tells the app.

The card's two outputs, "Speaker" and "Headphone", do not switch under a running stream, and a plug put in under the speaker turns the speaker off and nothing on. So at each change of the plug the runtime closes the output and opens it again, and `route` in `src/sound.rs` switches on whichever the card then allows. The app pauses what "This device" plays when its headphones are pulled, so the speaker never starts by itself.

The FM tuner is part of the MediaTek radio chip. Y2Linux's driver shows it as files under `/sys/devices/platform/18070000.connectivity/fm/`, for root: `power`, `frequency` (kHz), `seek`, `scan` and `state` (`src/fm.rs`). Its sound arrives only as the capture stream "Y2 FM Capture" on the sound card, at 48 kHz; the runtime reads it, brings it to the card's 44.1 kHz and plays it through the same output as everything else (`runtime/src/fm.rs`), Bluetooth included. Three things to know:

- The headphone cable is the antenna, also when the sound goes to Bluetooth. Without wired headphones the FM Radio page only asks for them.
- The tuner needs MediaTek's two files `mt6627_fm_v1_patch.bin` and `mt6627_fm_v1_coeff.bin` under `/lib/firmware/mediatek/mt6582/`, from the same `system.img` as the Wi-Fi firmware. A player set up before Y2Linux had FM may lack them; Y2Linux's `docs/FM-RADIO.md` says how to add them. The page says so when they are missing.
- Y2Linux switches the tuner off before the player sleeps and leaves it off. Play always switches it on and tunes again.

To try the tuner on a player without the interface (stop nothing; it only must not run while the app itself plays FM):

```
$Y2_SSH /data/apps/sonora/current/sonora-pocket --tuner                     # search the band and list what is found
$Y2_SSH /data/apps/sonora/current/sonora-pocket --tuner 98500 --seconds 10  # play 98.5 MHz quietly
```

In the simulator, `--fm` gives the made-up player a tuner and `--headphones in|out` plugs its headphones in and out.

## The owners' package

```
Y2LINUX_RELEASE=path/to/Y2Linux-…-first-install.zip scripts/build-release.sh y2
```

Besides the update ([docs/DEVELOPING.md](../../docs/DEVELOPING.md)), `dist/` then holds the owners' package, `Sonora-Pocket-Y2-VERSION.zip`, for first installs, and the update a player's own updater installs, `sonora-pocket-y2-update-VERSION.zip`; a release publishes those two files. The package also holds a second scatter file that puts Sonora Pocket back in front after a system update (`RESTORE.txt` there says how). The package is Y2Linux's first-install release with Sonora Pocket installed in its data image and made the app its system image starts (`devices/y2/scripts/make-firmware.py`). It is made only from the Y2Linux release named in `devices/y2/PLATFORM`; `devices/y2/scripts/check-platform.sh` shows what changed in a newer Y2Linux in the parts this app depends on.

Its boot splash is Sonora Pocket's load screen. `devices/y2/scripts/build-splash.sh` (which the release build runs) draws the screen's pictures with the app's own code (`ui/src/splash.rs`, through `devices/y2/splash`, `make-splash-art`) and cross-compiles `devices/y2/splash/splash.c`, Y2Linux's splash (MIT) changed to show them. `make-firmware.py` puts it in place of Reborn's, in the boot image's ramdisk and in the system image, with `/etc/init.d/S01sonora-version`, which tells it the app's version. The app starts from the splash's last frame, so the two read as one. It needs libdrm's headers on the computer that builds it (`libdrm-dev`). The restore package carries the same splash.

## Bundling a system update

A Sonora Pocket release can carry a Y2Linux release for the player's own updater to install. Most releases do not.

1. Test Sonora Pocket on the new Y2Linux (`devices/y2/scripts/check-platform.sh`, then on a player), and move `release` and `source` in `devices/y2/PLATFORM`. Keep its `api` unless Y2Linux changed the app contract: a release whose `api` the old system does not have is not offered to it, and then its system part never is either.
2. `devices/y2/scripts/bundle-system.sh TAG` (the Y2Linux release's tag, such as `baseline-322`) writes `devices/y2/SYSTEM-UPDATE`: the release's name, its sequence, its manifest's address and SHA-256. `scripts/build-release.sh y2` signs those into the manifest. Nothing of Y2Linux is copied; the player's updater fetches the package from Y2Linux's release and checks it against Y2Linux's own keys, after Sonora Pocket has checked that it is the release named.
3. Build the release's package from the same Y2Linux release's first-install zip (`Y2LINUX_RELEASE=… scripts/build-release.sh y2`), so that the restore scatter file inside it is for the system the update installs, and say so in the release notes.
4. After the release, `devices/y2/scripts/bundle-system.sh --none`, so the next one bundles nothing.

On the player: the Sonora Pocket half installs first, as any update. Once that version runs, it offers the system part on the Updates page and installs it only when the owner chooses (`y2-platform update check`, `stage --sequence`, `apply`). The system update replaces the root, so Reborn starts afterward; the restore scatter file in the release's package (BOOTIMG and Y2ROOT only, Y2Linux's preserve-data profile) puts Sonora Pocket back in front and keeps `/data`. The radio firmware lives on `/data/firmware/mt6582` and survives both.

## Installing a build by hand

```
scripts/install.sh y2            # copy to /data/apps/sonora
scripts/install.sh y2 --boot     # also make Sonora Pocket the app the player starts
scripts/install.sh y2 --unboot   # Reborn again
scripts/install.sh y2 --remove   # Reborn again, and delete Sonora Pocket
```

These are the shared scripts; what `--boot` and `--unboot` do on a Y2 is in `devices/y2/device.env` (`player_boot`, `player_unboot`). `--boot` moves `/usr/bin/reborn` aside to `/usr/bin/reborn.orig`, links Sonora Pocket in its place, and installs `/etc/init.d/S91sonora-keys`, which switches from Reborn to Sonora Pocket when both volume keys are held for three seconds. It also installs `/etc/init.d/S45sonora-backend`, which starts Sonora's backend early in the player's start-up (`sonora-pocket --start-backend`), while the radio is readied, for the app to take over when it starts. A Y2Linux system update replaces both; run `--boot` again afterward.

`scripts/dev-run.sh y2 ARGS` builds, copies the program over USB and runs it once with Reborn stopped. For day-to-day work, `scripts/push-wifi.sh y2` installs a build over Wi-Fi: `--setup` once over USB points the player's updater at this computer, and after that each run builds, signs and serves a new version and nudges the player to take it.

## If something goes wrong

- "Connecting" never goes away: look at `/data/apps/sonora/logs/backend.log`, and check the player's network in `/run/y2/network.json`. A backend starting up waits for every speaker to answer before it serves, so one speaker that has stopped answering holds it for a minute or two.
- The backend outlives the app. `/data/apps/sonora/state/backend` records its process, the build it came from and the fingerprint of its files (`BACKEND` in each build). An app whose build has the same fingerprint takes over the running backend; one with another fingerprint stops it and starts its own. The backend stops when the app switches to the stock player or shuts the player down, and `install.sh --unboot` stops it too. To start it afresh, kill the recorded process.
- "No speakers found": the player is on another network, or on a guest network that isolates devices.
- "Couldn't Start": Sonora Pocket exited five times in a row. Y2Linux saves an error report to Internal Storage, `Error Reports`. `scripts/install.sh y2 --unboot` brings Reborn back.
- The app's own messages: `/data/reborn/logs/startup-last.jsonl`.
- Radio firmware: `/run/y2/radio-firmware.json`, or `y2-platform firmware status`.

## Going back to stock

Flash the Innioasis firmware package with SP Flash Tool, as Y2Linux's own install guide describes.

## Pictures of the player

`devices/y2/promo/` holds a model of the Y2 for pictures and films of Sonora Pocket running on it, made for the page at sonoracontroller.com/pocket. It needs Blender 4.5 and, for two small scripts, Pillow.

- `y2.py` builds the player and renders one view of it with a simulator snapshot on its screen. Its opening comment lists the views, the body colors, and how the scene is laid out. `y2.blend` is the same scene saved, for opening in Blender.
- `wheel_icons.py` draws the marks on the wheel into `wheel-icons.png`.
- `render-all.sh BLENDER SNAPSHOTS OUT` renders every picture the page uses, and `pack.py OUT IMG` turns them into the WebP files the page serves.

The model is drawn from the player's published size and from measuring photographs; the maker's logo and the marks on the back are left off, and where the ports sit along the bottom edge is a guess. The page itself lives in Sonora's `gh-pages` branch, under `pocket/`.
