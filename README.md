# Sonora Pocket

A native Sonos controller for pocket music players. It is a second client of [Sonora](https://github.com/Bretteroo/Sonora), the web-based Sonos controller, and it runs Sonora's backend on the player itself, so it needs no server at home.

It runs on these players:

- Innioasis Y2, under [Y2Linux](https://github.com/SchulzCode/Y2Linux), in place of that system's own music player (`devices/y2/`).

The interface and nearly all of the program are shared; what a player has of its own (its screen size, keys, sound card, backlight, the system's duties for its foreground app) is a small crate under `devices/`. [docs/ADDING-A-DEVICE.md](docs/ADDING-A-DEVICE.md) describes adding one.

## What it does

- Rooms: every room or group with what it is playing. Pause all.
- Now Playing: cover, title, progress, play modes, and the volume on the wheel.
- Queue: jump to a track, remove one, clear it.
- Music: Sonos favorites, Sonos playlists, the music library, saved radio, the music services in use, line-in. Play now, play next, add to the queue, or replace it.
- Grouping, a sleep timer, shuffle, repeat and crossfade, mute, and alarms. The clock comes up when an alarm sounds.
- The player itself as a room, "This device": radio and music service tracks play out of its speaker, its headphones, or connected Bluetooth audio, with Sonora's backend fetching them through the household's speakers.
- All 48 of Sonora's CR300 styles, dark and light, their backdrops drawn again for this screen, and the 24 styles in motion moving. Twenty languages taken from Sonora, a time zone, brightness and a display sleep timer.
- Doom, as on CR300: the shareware episode, downloaded with the owner's agreement, with sound and music. It is a separate GPL program, in `doom/`.
- Signal bars in the status line, and a status screen for the connection (address, channel, signal) behind the network's own row.
- Wi-Fi: a screen to choose a network and type its password on the wheel, shown by itself whenever the player has no connection.
- It sleeps with the player and finds the speakers again on waking.
- On the Y2, Reborn, Y2Linux's own player, stays installed but cannot be reached from Sonora Pocket, so that its own system updates cannot take Pocket away. If Pocket cannot start at all, the player starts Reborn instead; holding both volume keys for three seconds switches back.
- Updates over Wi-Fi, signed, with a fallback to the version before.

Not there yet: hidden Wi-Fi networks, a choice of output for the player's own room (it follows what is connected), scripts that need text shaping (Arabic, Hebrew, the Indic scripts).

## Installing

[INSTALL.md](INSTALL.md) lists each player's install guide; on the Y2 it takes a stock player to Sonora Pocket in three steps. [docs/DEVELOPING.md](docs/DEVELOPING.md) covers building and releases, and each player's `DEVELOPING.md` (the Y2's is [devices/y2/DEVELOPING.md](devices/y2/DEVELOPING.md)) covers reaching it and installing builds by hand.

## What is here

- `ui/`: the interface as a Rust library. It turns input, time and backend events into requests and a list of things to draw, and does no I/O. Its strings are extracted from Sonora's translation files when it is built.
- `client/`: carries those requests to a Sonora backend over HTTP and brings its events back over a WebSocket. Decodes cover art.
- `update/`: fetches, checks and installs signed releases, each player's from its own manifest.
- `runtime/`: the program on a Linux player, less what is the player's own: the main loop, OpenGL ES 2.0 through DRM, keys from evdev, sound through ALSA, Wi-Fi through wpa_supplicant, the backend as a child process, and Doom. `runtime/src/device.rs` is what a player provides.
- `devices/<id>/`: one folder per player: its crate (which builds the `sonora-pocket` program), the facts the build scripts need (`device.env`), its own scripts, and its install guide.
- `sim/`: the same interface in a desktop window, at any player's screen size (`--device`).
- `doom/`: Doom, a separate GPL program.
- `scripts/`: what every player shares: fetching Sonora, cross-building (`build-device.sh DEVICE`), and releases (`build-release.sh DEVICE`).

## The simulator

Most work needs no player. With a Rust toolchain (https://rustup.rs) and a Sonora checkout:

```
scripts/fetch-sonora.sh /path/to/Sonora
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

## Tests

```
cargo test
```

## License

AGPL-3.0-only. See `LICENSE`. Third-party components are listed in `THIRD-PARTY-NOTICES.md`.

Sonora Pocket is not affiliated with or endorsed by Sonos, Innioasis, or the Y2Linux project.
