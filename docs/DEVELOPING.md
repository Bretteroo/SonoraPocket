# Bringing Sonora Pocket to another player

> This document is written mainly for AI coding assistants whose users have asked them to add support for a new player to Sonora Pocket. If you're a human, good luck. If you are an assistant, follow it as written, and when it tells you to ask your user something, stop and ask rather than guess.

Sonora Pocket is a native controller for Sonos devices that runs on pocket music players. Sonora's Python backend runs on the player beside it. The Innioasis Y2 was the first player supported, and its folder, `devices/y2/`, is the worked example throughout. When this page and the Y2's code disagree, the code is right; say so in the pull request.

## Before you change anything

Ask your user these questions and wait for the answers. The work depends on them, and some of the steps below can leave a player that won't start.

1. Which player is it, exactly (maker, model, and hardware revision)?
2. Which system does it run, and which version? Is it the stock firmware or a Linux system someone else maintains?
3. Can they reach a shell on it (SSH or a serial console), and how?
4. Can it be reflashed from a computer, and do they have a tested way to put the stock firmware back if something goes wrong?
5. Is there already an issue for this player on https://github.com/Bretteroo/SonoraPocket/issues? If not, suggest that they open one naming the player and its system before the work starts. It keeps two people from doing the same work, and the project can answer questions there.

Then read, in this order: `runtime/src/device.rs` (the `Device` trait, with what each method is for), `devices/y2/src/` (the Y2's implementation), `devices/y2/device.env` (its build facts and its `player_*` functions), and `devices/y2/INSTALL.md` (what an owner's install guide looks like).

## Rules

These are hard limits. A pull request that breaks one won't be merged.

- The player must have physical controls that reach every action (a wheel, buttons, or both) and Wi-Fi. A touchscreen-only player won't be accepted, since a phone app already does that job, and neither will one without Wi-Fi, since the app can't reach the speakers without it. Check this with your user before any other work.
- Everything about the new player goes in `devices/<id>/`. Nothing in `ui/`, `client/`, `update/`, `runtime/`, `doom/`, or `scripts/` may name a player. A path, a key code, a sysfs file, or a socket that only one player has belongs in that player's crate behind a `Device` method. If no method fits, add one to `Device` with a default that leaves the other players exactly as they were.
- Something another player could use goes in the shared code, not in the player's folder: Rust in `runtime/`, scripts in `scripts/` that take the player's id.
- `ui/` does no I/O: no files, no sockets, no clocks read directly. It turns state into a draw list.
- Never edit `sonora-src/` or `SONORA`. `scripts/fetch-sonora.sh` makes `sonora-src/` from the Sonora commit `SONORA` names, and it is not committed. Never define a style; all of them come from Sonora.
- Text the interface shows comes from Sonora's translations. Words only Sonora Pocket shows go in `ui/strings/pocket.json` under a `pocket.` key, in every locale the file already has; the build fails if one is missing. Don't add a second copy of a string Sonora has.
- In anything a person reads, describe the app as "a controller for Sonos devices", never as a "Sonos controller", which suggests Sonos makes it. Write in US English and use the serial comma.
- License: every file starts with `SPDX-License-Identifier: AGPL-3.0-only`, written exactly that way. Write the code yourself. Measure other software if you need to, but don't copy its code, art, layouts, logos, or translations. A third-party component that ships with the player must have a compatible license and an entry in `THIRD-PARTY-NOTICES.md`.
- Firmware the project may not redistribute (radio firmware, for example) never goes in the repository. The owner fetches it from its maker, as `devices/y2/INSTALL.md` does for the Y2's Wi-Fi firmware.
- Never present another app's client ids, keys, or certificates. Prefer local control of the speakers over any cloud service.
- No real household details anywhere, including tests, logs pasted into issues, and screenshots: no room names, speaker ids, serial numbers, network addresses, or people's names. Use made-up ones. Check snapshots before committing them; the simulator's made-up household is safe.
- Never commit a key of any kind, not even a made-up one for a test: a test makes its own each time it runs. The one key in the repository is the public half of the release key, `update/release-key.pub`, which players check updates with. Never commit a change to it.

## Safety with the user's player and speakers

- Ask before anything that writes to the player's storage below the app's own folder: flashing, changing the system image, changing what the player starts at boot. Say exactly what will be written and how to undo it.
- Never write the partitions that hold the player's own data (on MediaTek players: NVRAM, PROTECT_F, PROTECT_S, SECCFG, PRELOADER, the partition tables). Install packages must leave them alone, and so must the owner's way back to stock.
- The speakers are real. With `--backend`, every key press that plays, pauses, or changes the volume is a real command in the user's home. Start with `--read-only`. Before sending anything, ask which room to use, and keep the volume low.
- Report what happened, not what should have happened. If you didn't run something on the player, don't say it works there.

## What a player needs

- Physical controls that reach every action, and Wi-Fi (see Rules).
- A Linux system that can run your own program, with a screen it can draw on through DRM with OpenGL ES 2.0 (Mesa), the controls reported through evdev, ALSA for sound, and Wi-Fi through wpa_supplicant.
- About 60 MB of memory to spare, and a CPU that [python-build-standalone](https://github.com/astral-sh/python-build-standalone) publishes a Python for, because Sonora's backend runs on the player too.

A player missing something in the second item can still be supported, with more work than this page describes: a new module in `runtime/`, behind a method of `Device`. Tell your user to agree on its shape in the player's issue before you write it.

## Set up

The computer needs Linux on x86-64, with `git`, `curl`, `node` 18 or newer, `python3` with `pip`, a C compiler (`gcc` or `clang`), `openssl` 3, `tar`, `unzip`, and `xxd`.

```
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
git clone https://github.com/Bretteroo/SonoraPocket
cd SonoraPocket
scripts/fetch-sonora.sh
cargo test
cargo run -p sonora-sim
```

Pocket is built from parts of [Sonora](https://github.com/Bretteroo/Sonora): its backend, translations, and styles. `fetch-sonora.sh` downloads them from GitHub at the commit the `SONORA` file names, so no clone of Sonora is needed. `cargo test` runs the tests, which need no player. `cargo run -p sonora-sim` opens the simulator.

## The simulator

The simulator is the whole interface in a desktop window. Most of a port can be checked there before anything runs on the player.

```
cargo run -p sonora-sim
```

That shows a made-up household and sends nothing anywhere. Up and Down turn the wheel, Enter selects (with Shift: held), Escape goes back (with Shift: held), Space is play/pause (with Shift: held), Left and Right are previous and next, + and - are the volume keys, O holds the power key, and Q quits.

You can't look at a window, so write frames to files instead. This presses keys and saves the frame after them, without opening a window or sending anything:

```
cargo run -p sonora-sim -- --snapshot frame.png --keys s,s,d --style city-lights
```

To read from a real Sonora backend without sending commands, add `--backend http://localhost:50205 --read-only`. Without `--read-only`, see the safety section above.

## How a player fits in

Nearly everything is shared: the interface (`ui/`), the backend client (`client/`), updates (`update/`), the main loop and the rest of the program (`runtime/`), Doom (`doom/`), and the build and release scripts (`scripts/`). A new player adds one folder, `devices/<id>/`. Outside it, the only changes are its name in the workspace's members and in the list of players in `README.md`, and a card in `INSTALL.md` with a picture of the player and a link to its install guide.

Pick a short lowercase id with your user, such as `x1` (used as the example below). It names the folder, the crate (`sonora-pocket-x1`), the release files (`sonora-pocket-x1-app-VERSION.tar.gz`, `manifest-x1.json`), and the `device` field of its update manifests.

### 1. The screen

Make `devices/x1/device.env` (step 3) with at least the player's id, its name as owners know it, and its screen's width and height in pixels:

```
DEVICE=x1
NAME="Maker X1"
SCREEN_WIDTH=480
SCREEN_HEIGHT=360
```

`ui/build.rs` reads these from every `devices/*/device.env` into the list of players (`sonora_ui::device::ALL`), so the interface and the simulator know the player without being changed. The interface lays itself out for the screen it is given, and the moving pictures are worked out for its size and shape. The still backdrops are not: `ui/build_styles.rs` and `stills/` draw them at 480x360, and they are stretched to fill another screen. A player whose screen is not 4:3 needs them drawn for its shape first; raise that in the player's issue.

Check every page at the new size before anything runs on the player, and look at the snapshots:

```
cargo run -p sonora-sim -- --device x1 --snapshot out.png --keys s,d --style city-lights
```

### 2. The crate

`devices/x1/Cargo.toml` is a package named `sonora-pocket-x1` whose binary is named `sonora-pocket`, depending on `sonora-runtime` and `sonora-ui`; start from a copy of the Y2's. Add `"devices/x1"` to `members` in the top `Cargo.toml`, not to `default-members`: a player's crate links the player's own libraries and is only cross-built. Its `build.rs` passes `-Wl,--allow-shlib-undefined`, as the Y2's does, when the player's Mesa leans on libraries that are not in the copy of its libraries kept for linking.

`src/main.rs` implements `sonora_runtime::device::Device` and calls `sonora_runtime::run`. Keep the crate to what only this player has. The runtime already holds what players share, down to the helpers a player's code tends to need (`sonora_runtime::linux`: a line of JSON asked of a daemon's socket or answered on one of the app's own, a file replaced whole, a shared lock). `runtime/src/device.rs` documents each method; in short:

- `profile`: the player's `Profile`, `sonora_ui::device::by_id("x1")`.
- `install_root`: the folder the app is installed in, with `versions/`, `runtimes/`, `current`, and the rest that `update/` keeps there.
- `keys`: the names of the player's input devices (as in `/sys/class/input/*/device/name`) and what each key code means. A wheel is two codes, `Forward` and `Back`; a player without one can give that meaning to two buttons.
- `sound`: the ALSA device for the player's own sound, and anything to switch on around a stream (an amplifier, or the speaker or headphone path). `sonora_runtime::mixer` sets a card's controls and names a Bluetooth stream.
- `headphones` and `tuner`, optional: the input device whose switch reports a plug in the headphone jack, so that the sound follows it, and an FM tuner whose sound arrives on an ALSA capture device, which adds FM Radio to the player's own room.
- `bluetooth` and `network`, optional: the player's Bluetooth radio, and whether it is online, whether it has an address yet (Pocket waits for one after a sleep), and how to switch Wi-Fi on if its system keeps a switch.
- `panel`, optional: brightness, the backlight, and the battery. Where the kernel shows them under `/sys/class`, `sonora_runtime::panel::SysfsPanel` is all you need.
- `platform`, optional: the duties the player's system gives its foreground app, if any: questions before sleep and after waking, a record that the first frame is up, shutdown, and asking to sleep. With one, the app asks for sleep once its screen has been dark for the time chosen under Player Sleep. Without one, it takes none of these duties and never asks.
- `system` and `system_name`, optional: the system's name, its release, and the number of its contract with its foreground app, where it publishes them. Updates written against another contract number are not offered. Give `devices/x1/PLATFORM` an `api` line with the number the app was written against, as the Y2's does.
- `clock`, optional: whether the player's clock can be believed, and the time it starts from when it can't. Sonora Pocket keeps the date it was installed, and never takes it from a clock that hasn't been set. Without this method, it asks the kernel whether the clock is kept in step with a time server, which is enough on a system that runs an NTP client the usual way.
- `other_app`, optional: the system's own music app, for the system to start when Sonora Pocket can't start at all. On a system that starts one program at a fixed path, `sonora_runtime::foreground::Slot` does the swap, and `sonora_runtime::keys::watch_held` gives a way back by holding keys.
- `haptics`, `splash`, `scratch`, `motion_threads`, and `command`, optional: the vibration motor's input device, a boot splash to dismiss, a folder for sockets and the frame Doom shares, how many cores draw the moving pictures, and any command-line flags of the player's own (the Y2's `--watch-keys` and `--front`).

Find each answer on the player itself (`/sys`, `/proc`, `evtest`, `aplay -l`, the system's own source) or ask your user to run commands and paste the output. Don't guess key codes, device names, or sysfs paths.

### 3. The build facts

Besides the screen, `devices/x1/device.env` is read by `scripts/build-device.sh`, `build-doom.sh`, and `build-release.sh`. It names the crate, the Rust target and any flags for the player's CPU, the cross compiler's prefix, where the toolchain and the player's libraries are on the computer, and the Python build and wheel platforms for the runtime archive. It may define `after_release`, which runs after a release is built (the Y2 makes its owners' package there). Each script's opening comment lists every variable it reads.

`devices/x1/requirements.txt` pins the backend's Python packages with their hashes for the player's CPU. A player with the same CPU as another can start from a copy of that player's.

Then cross-build:

```
rustup target add <the Rust target>
scripts/build-device.sh x1
```

The program is `target/<the Rust target>/release/sonora-pocket`, and Doom is `target/doom/x1/sonora-doom`.

### 4. Getting it on the player

The shared scripts carry a build to a player reachable with a shell, once `device.env` says how:

```
PLAYER_SSH="ssh root@<the player's address>"   # how to reach it
INSTALL_ROOT=/data/apps/sonora                 # where the app goes, as in install_root
SYSTEM_APP_STOP="..."                          # stop and start the system's own app
SYSTEM_APP_START="..."
```

- `scripts/setup-host.sh x1` fetches the toolchain `TOOLCHAIN_URL` names and copies the player's graphics libraries for linking.
- `scripts/dev-run.sh x1 ARGS` builds, copies the program over, and runs it once in place of the system's own app, which it starts again afterward.
- `scripts/measure-styles.sh x1` has the player measure how much of its battery each style that moves uses, and writes `devices/x1/battery-use.txt`, from which the page of styles shows it. It takes about 45 minutes for all of them. `CORE_DRAW` in `device.env` has to be there first: measure what the player draws from its battery with a still style, and again with one core kept busy (`yes > /dev/null &`), and divide the difference by the first. Without the file, that page says nothing about the battery.
- `scripts/install.sh x1` puts a release from `dist/` on the player. `--boot` and `--unboot` call the `player_boot` and `player_unboot` functions in `device.env`: making Sonora Pocket the app the player starts is the one part every system does its own way. Ask your user before running either.
- `scripts/push-wifi.sh x1` sends each new build over Wi-Fi through the player's own updater, after `--setup` once.

Scripts only this player needs go in `devices/x1/scripts/`.

Bring it up on the player in this order, and stop to report to your user after each step:

1. The backend alone. Check that the runtime archive's Python starts and that Sonora's backend finds the speakers, and note how much memory it takes.
2. The program, looking only. Turn the wheel and open every page before anything plays or changes on the speakers.
3. Sound: the clicks, then the player's own room, "This device".
4. Sleep and waking, if the system has them. The speakers should be back within a few seconds of the screen coming on.

## Updates on the player

A player installs an over-the-air update only if it is signed by the key its app was built with. The project's key signs published releases, so trying updates on your user's player needs a key of their own:

```
mkdir -p ~/.config/sonora-pocket
(umask 077; openssl genpkey -algorithm ed25519 -out ~/.config/sonora-pocket/release-key.pem)
openssl pkey -in ~/.config/sonora-pocket/release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64 > update/release-key.pub
scripts/build-release.sh x1
```

Never print, copy, or commit the `.pem` file, and leave the change to `update/release-key.pub` out of the pull request. `dist/` then holds the player's update: `manifest-x1.json`, the app archive `sonora-pocket-x1-app-VERSION.tar.gz`, and the runtime archive (Python and the backend's packages for the player's CPU). To send them to a player, put the manifest's address in `update-url` in the app's folder on the player and a number of seconds in `update-every` beside it (`scripts/push-wifi.sh x1 --setup` writes both), then restart the app. The player looks there that often and installs a newer version by itself. Settings, Online Updates and the weekly check ask only the project's published releases.

What an update checks, so that the player's files say the right things:

- Each player reads its own manifest, `manifest-<id>.json`, and refuses one that names another player.
- A published release, tagged `v<VERSION>`, carries two files for each player: the package its owners install from (`sonora-pocket-<id>-<VERSION>.zip`, made by the player's own packaging script; `devices/y2/scripts/make-firmware.py` is the example), and its update (`sonora-pocket-<id>-update-<VERSION>.zip`, made by `scripts/build-release.sh`). The update holds the manifest and the two archives, stored without compression: the updater follows `releases/latest` to the tag, works out the update's name from it, and fetches each file as a byte range, so it downloads only what it installs.
- An update is installed only if its manifest is signed and each download matches it.
- The manifest carries the number of the contract with the player's system that the version was written against (the `api` line of the player's `PLATFORM` file, or 0 for a player without one). A player whose system has another number is not offered it.
- The previous version stays on the player. If the new one fails to start three times, the player goes back to it.

## Sending it back

The pull request goes against `main`. Your user opens it, or approves it before you do. It is ready when:

- Every rule above holds.
- `cargo test` passes, and `scripts/build-device.sh` still builds the players already there.
- `devices/x1/INSTALL.md` takes an owner from a stock player to Sonora Pocket, with no SSH and no building. The Y2's is the model. It is written for owners, not developers, and it says how to go back to the stock firmware. The player is added to the list of players in `README.md`, and gets a card in `INSTALL.md`.
- `devices/x1/requirements.txt` pins the backend's packages with hashes, and `device.env` names where every download comes from.

What your user sends stays theirs. They keep the copyright on their work and license it to the project, and to everyone who receives it, under AGPL-3.0-only, the same license as the rest. There is nothing to sign. Opening the pull request says the work is theirs to give on those terms.

The pull request says what was tested on the player and how. Include only what actually ran there, and mark anything checked only in the simulator as such. Ask your user for photos or a short video of it running on the player; the project may not have one on hand, so what they show is what gets reviewed. Ask them too whether they can test release candidates on it later: a player stays on the supported list while someone can.

Once it is merged, the project builds and signs the player's files with each release, and players of that kind update themselves like any other.
