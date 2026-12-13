# Installing Sonora on an Innioasis Y2

This takes a stock Y2 to one that starts Sonora when it is switched on. Read it through once first. Allow an evening: most of the time goes to step 1.

The player ends up running Y2Linux in place of Innioasis's Android, with Sonora in the place of Reborn, Y2Linux's own music player. Both changes can be undone (see "Going back").

## What you need

- An Innioasis Y2 and its USB cable.
- A Sonos system on a 2.4 GHz Wi-Fi network without WPA3. The Y2's radio does neither 5 GHz nor WPA3.
- A computer running Linux on x86-64, with `git`, `curl`, `node` (version 18 or newer), `python3` with `pip`, `openssl` version 3, `tar`, `unzip` and `xxd`. Step 1 can be done on Windows; the rest cannot yet.
- About 3 GB of free disk space.

## 1. Install Y2Linux, with your SSH key in it

Sonora is copied to the player over SSH, and Y2Linux allows SSH only to a key that is built into its data image. The public release image has none, so you make your own data image and flash that one.

1. Make a key for the player:

   ```
   ssh-keygen -t ed25519 -f ~/.ssh/y2linux_ed25519
   ```

2. Follow Y2Linux's own guide, https://github.com/SchulzCode/Y2Linux/blob/main/docs/INSTALL.md, up to the point where SP Flash Tool is about to write. It lists the downloads you need: SP Flash Tool, the Y2Linux release, and the Innioasis firmware package.

3. Make a data image with your key, as that guide's "Developers: SSH over USB" section describes:

   ```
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

4. In SP Flash Tool, point the USRDATA row at your `Y2DATA.img` in place of the release's, then flash as the guide says.

   If Y2Linux is already on the player without a key, flash only the USRDATA row with your image. That erases the player's settings and anything stored in its data partition.

5. Finish the guide: start the player, give it the Innioasis package for its radio firmware, and wait for Reborn's home screen.

## 2. Wi-Fi

Nothing to do yet. Sonora shows its Wi-Fi screen whenever the player has no connection, so the network can be joined after step 6. If you joined one in Reborn already, Sonora uses it.

The network has to be the one your Sonos system is on.

## 3. Reach the player over USB

Plug the player into the computer and wake it. It appears as a USB network adapter. The player is `10.42.0.1`; give the computer's new interface `10.42.0.2`:

```
ip -br link                                   # find the new interface
sudo ip address add 10.42.0.2/24 dev <interface>
ssh -i ~/.ssh/y2linux_ed25519 root@10.42.0.1 true && echo connected
```

The interface is made anew each time the cable goes in, so the address has to be set again unless you save it as a connection profile in your network manager.

SSH works only over USB and only while the player is awake. If a command hangs, press a key on the player.

Tell the scripts how to reach it:

```
export Y2_SSH="ssh -i $HOME/.ssh/y2linux_ed25519 -o BatchMode=yes root@10.42.0.1"
```

## 4. Get a release

There are no published releases yet, so for now this means building one (step 5). When there are, download `manifest.json` and the two `.tar.gz` files it names into a folder called `dist` inside a clone of this repository and go to step 6.

## 5. Build a release

1. Install Rust with the Y2's target:

   ```
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   rustup target add armv7-unknown-linux-gnueabihf
   ```

2. Clone this repository, and Sonora next to it:

   ```
   git clone https://github.com/Bretteroo/sonora-y2
   git clone https://github.com/Bretteroo/Sonora
   cd sonora-y2
   scripts/fetch-sonora.sh ../Sonora
   ```

   `fetch-sonora.sh` unpacks the Sonora release named in `SONORA_PIN` into `sonora-src/`. The backend that runs on the player and every translation come from there.

3. Fetch the cross toolchain and copy four graphics libraries from the player. The script prints two `export` lines; run them.

   ```
   scripts/setup-host.sh
   ```

4. Make a release key. The player installs over-the-air updates only if they are signed by the key its app was built with, so a build of your own needs a key of your own:

   ```
   mkdir -p ~/.config/sonora-y2
   (umask 077; openssl genpkey -algorithm ed25519 -out ~/.config/sonora-y2/release-key.pem)
   openssl pkey -in ~/.config/sonora-y2/release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64 > update/release-key.pub
   ```

   Keep the `.pem` file private and backed up. Without it you cannot publish an update that your player will accept.

5. Build:

   ```
   scripts/build-release.sh
   ```

   The first run downloads Python for the player and the backend's packages (about 60 MB). The result is three files in `dist/`.

## 6. Install

Copy the release to the player:

```
scripts/install.sh
```

This writes only to `/data/apps/sonora` and changes nothing else. To look before committing, run it once by hand: the script below stops Reborn, runs Sonora for a minute, and starts Reborn again.

```
$Y2_SSH 'cat > /data/apps/sonora/try-on-player.sh' < scripts/try-on-player.sh
$Y2_SSH 'SONORA_BIN=/data/apps/sonora/current/sonora-y2 sh /data/apps/sonora/try-on-player.sh --seconds 60'
```

The first start takes about half a minute while the backend finds the speakers. The screen says "Connecting" until it has.

Then make Sonora the app the player starts:

```
scripts/install.sh --boot
```

This moves `/usr/bin/reborn` aside to `/usr/bin/reborn.orig` and links Sonora in its place, so Y2Linux's own supervisor starts and restarts it, and its sleep, shutdown and update checks keep working. It also installs `/etc/init.d/S91sonora-keys`, the watcher described under "Switching between Sonora and Reborn".

## 7. First things to set

- Wi-Fi, if the player is not on a network: the Wi-Fi screen is already showing. Choose the network and type its password on the wheel. Select takes the character under the mark, Back deletes one, Next and Previous jump between lowercase, capitals, digits and symbols, and Done (one turn back from "a", or a held Select) joins. Networks the radio cannot join are shown dimmed.
Settings is the last row of the rooms list.

- Settings, Time Zone. The player's clock is UTC until you choose an offset. There is no daylight saving rule; change the offset when the clocks change.
- Settings, Language.
- Settings, Display Sleep Timer and Brightness.

## Using it

- Wheel: move through a list. On Now Playing it sets the volume.
- Center button: select. Held: a menu for the focused row (ways to play an item, grouping for a room, removal for a queue track).
- Back: go back. Held: go to the rooms list.
- Play/pause, next and previous act on the room being controlled from any screen. The volume keys on the side too.
- Power: screen off, and the player sleeps a moment later. Any key wakes it. After a sleep it needs ten to fifteen seconds to find the speakers again.

## Updates

Settings, Online Updates looks for a newer release, and Update downloads and installs it over Wi-Fi. The app restarts itself when done. The player also looks once a day and marks the Settings row when there is something.

An update is installed only if its manifest is signed by the release key and each download matches the manifest. The version before stays on the player; if the new one fails to start three times, the player goes back to it by itself.

The app looks at the address built into it. To use another, put the address of a `manifest.json` in `/data/apps/sonora/update-url`. To publish an update of your own, raise `version` in `Cargo.toml`, run `scripts/build-release.sh`, and put the three files from `dist/` where that address points.

### Y2Linux updates

A Y2Linux system update replaces the system partition and with it the link and the watcher from step 6. The player then starts Reborn. Sonora and its settings are on the data partition and survive. Run `scripts/install.sh --boot` again afterward.

Three things keep a system update from leaving Sonora broken:

- Y2Linux numbers the contract between it and its foreground app (`platform_api_version` in `/etc/y2linux/versions.json`). Each Sonora release names the number it was written for, under the release signature. Sonora does not install a release written for another number, and `--boot` does not put Sonora in front of a Y2Linux with another number.
- Sonora remembers the Y2Linux release it last ran well on. If the system has changed since and Sonora then fails to start three times, it puts Reborn back in front instead of going back to an older Sonora.
- `PLATFORM` records the Y2Linux release and commit this version was tested against. Before recommending a new Y2Linux release, run `scripts/check-platform.sh` on a Y2Linux checkout: it lists what changed in the files Sonora depends on.

## Switching between Sonora and Reborn

Both stay installed, and the player starts whichever was chosen last.

- From Sonora to Reborn: Settings, Reborn (the last row), OK.
- From Reborn to Sonora: hold both volume keys together for three seconds. Reborn has no menu for other apps, so a small watcher installed by `--boot` listens for this. The volume may move a step or two while the keys are held.

From the computer, `scripts/install.sh --unboot` and `scripts/install.sh --boot` do the same.

## Going back

To remove Sonora and its watcher and leave the player with Reborn:

```
scripts/install.sh --remove
```

To stock Android: flash the Innioasis firmware package with SP Flash Tool, as Y2Linux's guide describes.

## If something goes wrong

- "Connecting" never goes away: the backend is not answering. Look at `/data/apps/sonora/logs/backend.log` on the player. Check that the player is on the Sonos system's network (`$Y2_SSH 'cat /run/y2/network.json'`).
- "No speakers found": the backend runs but found no Sonos system. The player is probably on a different network or a guest network that isolates devices. Settings, Wi-Fi changes the network.
- The screen says "Couldn't Start": Sonora exited five times in a row. Y2Linux saves an error report, and `scripts/install.sh --unboot` over USB brings Reborn back.
- The app's own messages: `/data/reborn/logs/startup-last.jsonl` (the supervisor keeps that name).
