# Bringing Sonora Pocket to another player

This page is for someone who has a pocket music player that Sonora Pocket doesn't run on yet and wants to change that. It covers what a player needs, how to get Sonora Pocket running on yours, and how to send that work back so that it ships with the project.

The Innioasis Y2 was the first player supported by Sonora Pocket, and its folder, `devices/y2/`, is the worked example throughout.

## What a player needs

- Physical controls that reach every action: a wheel, keys, or both. A player with only a touchscreen will not be accepted to the repo, since a phone app already does that job.
- A Linux system you can put your own program on, with a screen it can draw on through DRM with OpenGL ES 2.0 (Mesa), the controls reported through evdev, ALSA for sound, and Wi-Fi through wpa_supplicant.
- About 60 MB of memory to spare and a CPU that [python-build-standalone](https://github.com/astral-sh/python-build-standalone) publishes a Python for, because Sonora's backend runs on the player too.

A player that lacks one of the second group can still be brought in, with more work than this page describes: a new module in `runtime/`, behind a method of `Device`. Open an issue first so we can agree on its shape.

Before you start, open an issue that names the player and the system it runs. It keeps two people from doing the same work, and it is the place to ask questions as you go.

## Set up

You need a Linux computer on x86-64 with `git`, `curl`, `node` 18 or newer, `python3` with `pip`, `openssl` 3, `tar`, `unzip` and `xxd`.

```
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
git clone https://github.com/Bretteroo/SonoraPocket
git clone https://github.com/Bretteroo/Sonora
cd SonoraPocket
scripts/fetch-sonora.sh ../Sonora
cargo test
cargo run -p sonora-sim
```

`fetch-sonora.sh` copies in the parts of Sonora that Pocket is built from: the backend, the translations, and the styles. `cargo test` runs the tests, which need no player. `cargo run -p sonora-sim` then opens the simulator.

## The simulator

The simulator is the whole interface in a desktop window. Most of a port can be checked there before anything runs on the player.

```
cargo run -p sonora-sim
```

That shows a made-up household and sends nothing anywhere. Up and Down turn the wheel, Enter selects (with Shift: held), Escape goes back (with Shift: held), Space is play/pause, Left and Right are previous and next, + and - are the volume keys, O holds the power key, Q quits.

To control a real Sonora backend, where every key press that plays, pauses or changes volume is a real command:

```
cargo run -p sonora-sim -- --backend http://localhost:50205
```

Add `--read-only` to look without sending commands. To write one frame to a file without opening a window, after pressing some keys:

```
cargo run -p sonora-sim -- --snapshot frame.png --keys s,s,d --style city-lights
```

## How a player fits in

Nearly everything is shared: the interface (`ui/`), the backend client (`client/`), updates (`update/`), the main loop and the rest of the program (`runtime/`), Doom (`doom/`), and the build and release scripts (`scripts/`). A new player adds one folder, `devices/<id>/`, and nothing outside it but its name in the workspace's members and in the two lists of players in `README.md` (the players it runs on, and their install guides).

Pick a short lowercase id for the player, such as `x1`. It names its folder, its crate (`sonora-pocket-x1`), its release files (`sonora-pocket-x1-app-VERSION.tar.gz`, `manifest-x1.json`) and the `device` field of its update manifests.

### 1. The screen

Make `devices/x1/device.env` (step 3) and give it at least the player's id, its name as owners know it, and its screen's width and height in pixels:

```
DEVICE=x1
NAME="Maker X1"
SCREEN_WIDTH=480
SCREEN_HEIGHT=360
```

`ui/build.rs` reads these from every `devices/*/device.env` into the list of players (`sonora_ui::device::ALL`), so the interface and the simulator know the player without being changed. The interface lays itself out for the screen it is given, and the moving pictures are worked out for its size and shape. The still backdrops are not yet: `ui/build_styles.rs` draws them at 480x360 when `ui` is built, and they are stretched to fill another screen. A player whose screen is not 4:3 needs them drawn for its shape first. Check every screen in the simulator before anything runs on the player:

```
cargo run -p sonora-sim -- --device x1
cargo run -p sonora-sim -- --device x1 --snapshot out.png --keys s,d --style city-lights
```

### 2. The crate

`devices/x1/Cargo.toml` is a package named `sonora-pocket-x1` whose binary is named `sonora-pocket`, depending on `sonora-runtime` and `sonora-ui` (copy the Y2's). Add `"devices/x1"` to `members` in the top `Cargo.toml`, not to `default-members`: a player's crate links the player's own libraries and is only cross-built. Its `build.rs` gives the program `-Wl,--allow-shlib-undefined`, as the Y2's does, when the player's Mesa leans on libraries that are not in the copy of its libraries kept for linking.

`src/main.rs` implements `sonora_runtime::device::Device` and calls `sonora_runtime::run`. Keep the crate to what only your player has. The runtime already holds what players share, down to the helpers a player's own code tends to need (`sonora_runtime::linux`: a line of JSON asked of a daemon's socket or answered on one of the app's own, a file replaced whole, a shared lock). If you write something another player could use, put it in `runtime/`. What each method is for is written beside it in `runtime/src/device.rs`. In short:

- `profile`: the player's `Profile`, `sonora_ui::device::by_id("x1")`.
- `install_root`: the folder the app is installed in, with `versions/`, `runtimes/`, `current` and the rest that `update/` keeps there.
- `keys`: the names of the player's input devices (as in `/sys/class/input/*/device/name`) and what each key code means. A wheel is two codes, `Forward` and `Back`; a player without one can give the same meaning to two buttons.
- `sound`: the ALSA device to play the player's own sound on, and anything to switch on around a stream (an amplifier, the speaker or headphone path). `sonora_runtime::mixer` sets a card's controls and names a Bluetooth stream.
- `headphones` and `tuner`, optional: the input device whose switch reports a plug in the headphone jack, so that the sound follows it, and an FM tuner whose sound arrives on an ALSA capture device, which adds FM Radio to the player's own room.
- `panel`, optional: brightness, the backlight, and the battery's charge. Where the kernel shows them under `/sys/class`, `sonora_runtime::panel::SysfsPanel` is the whole of it.
- `network`, optional: whether the player is online, and how to switch Wi-Fi on if its system keeps a switch.
- `platform`, optional: the duties the player's system gives its foreground app, if it gives any: questions before sleep and after waking, a record that the first frame is up, shutdown, asking to sleep. Without one, the app takes none of these duties and never asks for sleep.
- `system`, optional: the system's release and the number of its contract with its foreground app, where it publishes them. Updates written against another contract are not offered. Give `devices/x1/PLATFORM` an `api` line with the number the app was written against, as the Y2's does.
- `other_app`, optional: the system's own app, when Sonora Pocket takes its place, so that a Settings row can put it back in front. On a system that starts one program at a fixed path, `sonora_runtime::foreground::Slot` does the swap, and `sonora_runtime::keys::watch_held` is a way back by holding keys.
- `splash`, `scratch`, `motion_threads`, `command`: a boot splash to dismiss, a folder for sockets and the frame Doom shares, how many cores draw the moving pictures, and any flags of the player's own (the Y2's `--watch-keys` and `--front`).

### 3. The build facts

Besides the screen, `devices/x1/device.env` is read by `scripts/build-device.sh`, `build-doom.sh` and `build-release.sh`. It names the crate, the Rust target and any flags for the player's CPU, the cross compiler's prefix and where the toolchain and the player's libraries are on your computer, and the Python build and wheel platforms for the runtime archive. It may define `after_release`, which runs after a release is built (the Y2 makes its owners' package there).

`devices/x1/requirements.txt` pins the backend's Python packages with their hashes for the player's CPU. A player with the same CPU as another can copy that player's.

Then cross-build it:

```
rustup target add <the Rust target>
scripts/build-device.sh x1
```

The program is `target/<the Rust target>/release/sonora-pocket`, and Doom is `target/doom/x1/sonora-doom`.

### 4. Getting it on the player

The shared scripts carry a build to a player you can reach with a shell, once `device.env` says how:

```
PLAYER_SSH="ssh root@<the player's address>"   # how to reach it
INSTALL_ROOT=/data/apps/sonora                 # where the app goes, as in install_root
SYSTEM_APP_STOP="..."                          # stop and start the system's own app
SYSTEM_APP_START="..."
```

- `scripts/setup-host.sh x1` fetches the toolchain `TOOLCHAIN_URL` names and copies the player's graphics libraries for linking.
- `scripts/dev-run.sh x1 ARGS` builds, copies the program over, and runs it once in place of the system's own app, which it starts again afterward.
- `scripts/install.sh x1` puts a release from `dist/` on the player. `--boot` and `--unboot` call your `player_boot` and `player_unboot` functions in `device.env`: making Sonora Pocket the app the player starts is the one part every system does its own way.
- `scripts/push-wifi.sh x1` sends each new build over Wi-Fi through the player's own updater, after `--setup` once.

Each script's opening comment lists everything it reads. Scripts that only your player needs go in `devices/x1/scripts/`.

A first run on the player goes best in this order:

1. The backend alone. Check that the runtime archive's Python starts and that Sonora's backend finds your speakers, and note how much memory it takes.
2. The program itself. Look first: turn the wheel and open every page before you play or change anything on your speakers.
3. Sound: the clicks, then the player's own room, "This device".
4. Sleep and waking, if the player's system has them. The speakers should be back within a few seconds of the screen coming on.

## Updates on your player

Players install over-the-air updates only if they are signed by the key their app was built with. The project's key signs the published releases, so to try updates on your own player you need a key of your own:

```
mkdir -p ~/.config/sonora-pocket
(umask 077; openssl genpkey -algorithm ed25519 -out ~/.config/sonora-pocket/release-key.pem)
openssl pkey -in ~/.config/sonora-pocket/release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64 > update/release-key.pub
scripts/build-release.sh x1
```

Keep the `.pem` file private, and leave the change to `update/release-key.pub` out of what you submit. `dist/` then holds your player's update: `manifest-x1.json`, the app archive `sonora-pocket-x1-app-VERSION.tar.gz`, and the runtime archive (Python and the backend's packages for the player's CPU). To point a player at them, put the address of the manifest in `update-url` in the app's folder on the player; Settings, Online Updates then installs from there.

What an update checks, so that you know what your player's files have to say:

- Each player reads its own manifest, `manifest-<id>.json`, and refuses one that names another player.
- A published release, tagged `v<VERSION>`, carries two files for each player: the package its owners install from (`Sonora-Pocket-<ID>-<VERSION>.zip`, the id in capitals; a player's packaging script makes it, `devices/y2/scripts/make-firmware.py` is the example), and its update (`sonora-pocket-<id>-update-<VERSION>.zip`, which `scripts/build-release.sh` makes). The update holds the manifest and the two archives, stored without compression: the updater follows `releases/latest` to the tag, works the update's name out from it, and fetches each file as a stretch of it, so it downloads only what it installs.
- An update is installed only if its manifest is signed and each download matches it.
- The manifest carries the number of the contract with the player's system that the version was written against (the `api` line of the player's `PLATFORM` file, or 0 for a player without one). A player whose system has another number is not offered it.
- The version before stays on the player. If the new one fails to start three times, the player goes back to it.

## Sending it back

Open a pull request against `main`. It is ready when:

- Everything about the player is in `devices/x1/`. Nothing in `ui/`, `client/`, `update/`, `runtime/`, `doom/` or `scripts/` names your player. Where the shared code had no place for something your player needs, the pull request adds a method to `Device` with a default that leaves other players as they were.
- `cargo test` passes, and `scripts/build-device.sh` still builds the players already there.
- `devices/x1/INSTALL.md` takes an owner from a stock player to Sonora Pocket, with no SSH and no building. The Y2's is the model. Your player is added to both lists in `README.md`: the players it runs on, and under Installing.
- `devices/x1/DEVELOPING.md` says what the next person working on this player needs: how to reach it, how to install a build by hand, and what to look at when something goes wrong.
- `devices/x1/requirements.txt` pins the backend's packages with hashes, and `device.env` names where every download comes from.
- Every file starts with `SPDX-License-Identifier: AGPL-3.0-only`, and the work is your own. Measure other software if you need to; don't copy its code, art, or layouts. Anything third-party that ships with your player is listed in `THIRD-PARTY-NOTICES.md` with a compatible license. Firmware the project may not redistribute stays out of the repository: have owners fetch it from its maker, as the Y2's install guide does for its radio firmware.
- No real household details anywhere: no room names, speaker ids, serial numbers, network addresses, or people's names. Use made-up ones.

What you send stays yours. You keep the copyright on your work and license it to the project, and to everyone who receives it, under AGPL-3.0-only, the same license as the rest. There is nothing to sign. Opening the pull request says that the work is yours to give on those terms.

In the pull request, say what you tested on the player and how, and include photos or a short video of it running. We may not have your player on hand, so what you show is what we review. Say too whether you can test release candidates on it later; a player stays on the supported list while someone can.

Once it is merged, the project builds and signs your player's files with each release, and players of that kind update themselves like any other.
