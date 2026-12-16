# Adding a player

Sonora Pocket runs on a player that has a Linux kernel, a screen it can draw on through DRM with OpenGL ES 2.0 (Mesa), keys or a wheel reported through evdev, ALSA for sound, and Wi-Fi through wpa_supplicant. Sonora's backend runs on the player too, so it also needs about 60 MB of memory to spare and a CPU that python-build-standalone publishes a Python for. A player that lacks one of these needs more than this page describes: a new module in `runtime/`, behind a method of `Device`.

Submissions for new players are welcome, with one condition: the player must have physical controls (a wheel, keys, or both) that reach every action. A player with only a touchscreen is not accepted, since a phone app already does that job.

Everything else is shared: the interface (`ui/`), the backend client (`client/`), updates (`update/`), the main loop and the rest of the program (`runtime/`), Doom (`doom/`), and the build and release scripts (`scripts/`). A new player adds one folder, `devices/<id>/`, and nothing outside it but its name in the workspace's members and in the lists of players in `README.md` and `INSTALL.md`. The Y2's folder, `devices/y2/`, is the example to copy from.

Pick a short lowercase id for the player, such as `x1`. It names its folder, its crate (`sonora-pocket-x1`), its release files (`sonora-pocket-x1-app-VERSION.tar.gz`, `manifest-x1.json`) and the `device` field of its update manifests.

## 1. The screen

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

## 2. The crate

`devices/x1/Cargo.toml` is a package named `sonora-pocket-x1` whose binary is named `sonora-pocket`, depending on `sonora-runtime` and `sonora-ui` (copy the Y2's). Add `"devices/x1"` to `members` in the top `Cargo.toml`, not to `default-members`: a player's crate links the player's own libraries and is only cross-built. Its `build.rs` gives the program `-Wl,--allow-shlib-undefined`, as the Y2's does, when the player's Mesa leans on libraries that are not in the copy of its libraries kept for linking.

`src/main.rs` implements `sonora_runtime::device::Device` and calls `sonora_runtime::run`. What each method is for is written beside it in `runtime/src/device.rs`. In short:

- `profile`: the player's `Profile`, `sonora_ui::device::by_id("x1")`.
- `install_root`: the folder the app is installed in, with `versions/`, `runtimes/`, `current` and the rest that `update/` keeps there.
- `keys`: the names of the player's input devices (as in `/sys/class/input/*/device/name`) and what each key code means. A wheel is two codes, `Forward` and `Back`; a player without one can give the same meaning to two buttons.
- `sound`: the ALSA device to play the player's own sound on, and anything to switch on around a stream (an amplifier, the speaker or headphone path).
- `panel`, optional: brightness, the backlight, and the battery's charge.
- `network`, optional: whether the player is online, and how to switch Wi-Fi on if its system keeps a switch.
- `platform`, optional: the duties the player's system gives its foreground app, if it gives any: questions before sleep and after waking, a record that the first frame is up, shutdown, asking to sleep. Without one, the app takes none of these duties and never asks for sleep.
- `system`, optional: the system's release and the number of its contract with its foreground app, where it publishes them. Updates written against another contract are not offered. Give `devices/x1/PLATFORM` an `api` line with the number the app was written against, as the Y2's does.
- `other_app`, optional: the system's own app, when Sonora Pocket takes its place, so that a Settings row can put it back in front.
- `splash`, `scratch`, `motion_threads`, `command`: a boot splash to dismiss, a folder for sockets and the frame Doom shares, how many cores draw the moving pictures, and any flags of the player's own (the Y2's `--watch-keys` and `--front`).

## 3. The build facts

Besides the screen, `devices/x1/device.env` is read by `scripts/build-device.sh`, `build-doom.sh` and `build-release.sh`. It names the crate, the Rust target and any flags for the player's CPU, the cross compiler's prefix and where the toolchain and the player's libraries are on the developer's computer, and the Python build and wheel platforms for the runtime archive. It may define `after_release`, which runs after a release is built (the Y2 makes its owners' package there).

`devices/x1/requirements.txt` pins the backend's Python packages with their hashes for the player's CPU. A player with the same CPU as another can copy that player's.

Then:

```
rustup target add <the Rust target>
scripts/build-device.sh x1
scripts/build-release.sh x1
```

## 4. Getting it on the player

How a build reaches the player, and how the player's system starts it, is the player's own. Put those scripts in `devices/x1/scripts/` and describe them in `devices/x1/DEVELOPING.md`. Write `devices/x1/INSTALL.md` for owners, add it to the top `INSTALL.md`, and add the player to the list in `README.md`.

Once a release with `manifest-x1.json` is published, players of that kind update themselves like any other.
