# Working on Sonora with a Y2

For owners, [INSTALL.md](../INSTALL.md) is the whole install. This page is for working on the app: reaching the player over SSH, building, and installing builds by hand. It needs a Linux computer on x86-64 with `git`, `curl`, `node` 18 or newer, `python3` with `pip`, `openssl` 3, `tar`, `unzip`, `xxd` and e2fsprogs.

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

Flash it to the USRDATA row with SP Flash Tool (Download Only). That erases the player's data partition, Sonora included if it was installed from the owners' package, so install Sonora afterward with `scripts/install.sh --boot`.

Plugged in and awake, the player is a USB network adapter at `10.42.0.1`. Give the computer's new interface `10.42.0.2`:

```
ip -br link
sudo ip address add 10.42.0.2/24 dev <interface>
export Y2_SSH="ssh -i $HOME/.ssh/y2linux_ed25519 -o BatchMode=yes root@10.42.0.1"
```

The interface is new each time the cable goes in. SSH works only over USB and only while the player is awake; if a command hangs, press a key on the player.

## Building a release

```
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup target add armv7-unknown-linux-gnueabihf
git clone https://github.com/Bretteroo/sonora-y2
git clone https://github.com/Bretteroo/Sonora
cd sonora-y2
scripts/fetch-sonora.sh ../Sonora
scripts/setup-host.sh            # prints two export lines; run them
```

The player installs over-the-air updates only if they are signed by the key its app was built with, so a build of your own needs a key of your own:

```
mkdir -p ~/.config/sonora-y2
(umask 077; openssl genpkey -algorithm ed25519 -out ~/.config/sonora-y2/release-key.pem)
openssl pkey -in ~/.config/sonora-y2/release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64 > update/release-key.pub
```

Keep the `.pem` file private and backed up. Then:

```
Y2LINUX_RELEASE=path/to/Y2Linux-…-first-install.zip scripts/build-release.sh
```

`dist/` then holds the update (`manifest.json` and two `.tar.gz` files) and the owners' package, `Sonora-Y2-VERSION.zip`. The package is Y2Linux's first-install release with Sonora installed in its data image and made the app its system image starts (`scripts/make-firmware.py`). It is made only from the Y2Linux release named in `PLATFORM`.

## Installing a build by hand

```
scripts/install.sh            # copy to /data/apps/sonora
scripts/install.sh --boot     # also make Sonora the app the player starts
scripts/install.sh --unboot   # Reborn again
scripts/install.sh --remove   # Reborn again, and delete Sonora
```

`--boot` moves `/usr/bin/reborn` aside to `/usr/bin/reborn.orig`, links Sonora in its place, and installs `/etc/init.d/S91sonora-keys`, which switches from Reborn to Sonora when both volume keys are held for three seconds. A Y2Linux system update replaces both; run `--boot` again afterward.

For day-to-day work, `scripts/push-wifi.sh` installs a build over Wi-Fi (see CLAUDE.md).

## Updates

Settings, Online Updates installs a newer release over Wi-Fi. An update is installed only if its manifest is signed by the release key and each download matches it. The version before stays on the player, and if the new one fails to start three times, the player goes back to it. To use another update address, put the address of a `manifest.json` in `/data/apps/sonora/update-url`.

## If something goes wrong

- "Connecting" never goes away: look at `/data/apps/sonora/logs/backend.log`, and check the player's network in `/run/y2/network.json`.
- "No speakers found": the player is on another network, or on a guest network that isolates devices.
- "Couldn't Start": Sonora exited five times in a row. Y2Linux saves an error report to Internal Storage, `Error Reports`. `scripts/install.sh --unboot` brings Reborn back.
- The app's own messages: `/data/reborn/logs/startup-last.jsonl`.
- Radio firmware: `/run/y2/radio-firmware.json`, or `y2-platform firmware status`.

## Going back to stock

Flash the Innioasis firmware package with SP Flash Tool, as Y2Linux's own install guide describes.
