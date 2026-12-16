<p align="center">
  <img src="docs/images/sonora-pocket-logo.png" alt="Sonora Pocket" width="620">
</p>

<p align="center">
  <b>A Sonos controller that fits in your pocket.</b><br><br>
  <b>Sonora Pocket</b> is free software that runs on inexpensive handheld hardware.<br>It's based on <a href="https://github.com/Bretteroo/Sonora">Sonora</a>, the free, project that brings Sonos device control to any device with a browser.
</p>

<p align="center">
  <a href="https://sonoracontroller.com/pocket/">Website</a> ·
  <a href="devices/y2/INSTALL.md">Install on a Y2</a> ·
  <a href="https://github.com/Bretteroo/SonoraPocket/releases">Releases</a> ·
  <a href="https://github.com/Bretteroo/Sonora">Sonora for the web</a>
</p>

<p align="center">
  <img src="docs/images/y2-trio.webp" alt="Three Innioasis Y2 players running Sonora Pocket: a house's rooms in the Poolside style, the same rooms in City Lights, and Now Playing in the Dragon Skin style" width="860">
</p>

<img src="docs/images/y2-logo.webp" alt="An Innioasis Y2 starting Sonora Pocket, its logo on the screen" width="250" align="right">

Sonora Pocket is a native Sonos controller for pocket music players. It is a second client of [Sonora](https://github.com/Bretteroo/Sonora), the web-based Sonos controller, and it runs Sonora's backend on the player itself, so it needs no server at home. Turn the player on, join your Wi-Fi, and your rooms are there.

It runs on these players:

- Innioasis Y2, under [Y2Linux](https://github.com/SchulzCode/Y2Linux), in place of that system's own music player (`devices/y2/`).

The interface and nearly all of the program are shared; what a player has of its own (its screen size, keys, sound card, backlight, the system's duties for its foreground app) is a small crate under `devices/`. [docs/DEVELOPING.md](docs/DEVELOPING.md) is the guide to bringing Sonora Pocket to another player and sending that work back.

The Y2 is the only player supported so far, and submissions for others are welcome. A player has to have physical controls, such as a wheel or keys, that reach every action. One with only a touchscreen won't be accepted: at that point, why wouldn't you just use a phone app?

<br clear="right">

## What it does

- Rooms: every room or group with what it is playing. Pause all.
- Now Playing: cover, title, progress, play modes, and the volume on the wheel.
- Queue: jump to a track, remove one, clear it.
- Music: Sonos favorites, Sonos playlists, the music library, saved radio, the music services in use, line-in. Play now, play next, add to the queue, or replace it.
- Grouping, a sleep timer, shuffle, repeat and crossfade, mute, and alarms. The clock comes up when an alarm sounds.
- The player itself as a room, "This device": radio and music service tracks play out of its speaker, its headphones, or Bluetooth audio paired and chosen under Settings, with Sonora's backend fetching them through the household's speakers.
- All 48 of Sonora's CR300 styles, dark and light, their backdrops drawn again for this screen, and the 24 styles in motion moving. Twenty languages taken from Sonora, a time zone, brightness and a display sleep timer.
- Doom, as on CR300: the shareware episode, downloaded with the owner's agreement, with sound and music. It is a separate GPL program, in `doom/`.
- Signal bars in the status line, and a status screen for the connection (address, channel, signal) behind the network's own row.
- Wi-Fi: a screen to choose a network and type its password on the wheel, shown by itself whenever the player has no connection.
- It sleeps with the player and finds the speakers again on waking.
- On the Y2, Reborn, Y2Linux's own player, stays installed but cannot be reached from Sonora Pocket, so that its own system updates cannot take Pocket away. If Pocket cannot start at all, the player starts Reborn instead; holding both volume keys for three seconds switches back.
- Updates over Wi-Fi, signed, with a fallback to the version before.

<p align="center">
  <img src="docs/images/y2-now-playing.webp" alt="Now Playing on a black player: a cover, the song's title and artist, and a progress bar" height="330">
  &nbsp;&nbsp;
  <img src="docs/images/y2-menu.webp" alt="A room's menu in the Northern Lights style on a teal player: Volume, Mute, Shuffle, Repeat, Crossfade, and Alarms & Timers" height="330">
  &nbsp;&nbsp;
  <img src="docs/images/y2-output.webp" alt="The Output page on a silver player: Headphone Jack, Speaker, and Bluetooth headphones" height="330">
</p>

Not there yet: hidden Wi-Fi networks, scripts that need text shaping (Arabic, Hebrew, the Indic scripts).

## Styles

All 48 of CR300's styles, drawn again for a 480x360 screen. Twenty-four of them move.

<p align="center">
  <img src="docs/images/y2-styles.webp" alt="Six players, in purple, yellow, red, blue, pink and light yellow, showing the same rooms in six styles: City Lights, Dune, Long Play, Northern Lights, Paper White, and Poolside" width="900">
</p>

The players pictured here are 3D renderings, with screens taken from the simulator and a made-up household on them. The model and its scripts are in [devices/y2/promo/](devices/y2/promo/).

## Installing

[INSTALL.md](INSTALL.md) lists each player's install guide; on the Y2 it takes a stock player to Sonora Pocket in three steps. To bring Sonora Pocket to a player it doesn't run on yet, see [docs/DEVELOPING.md](docs/DEVELOPING.md). Each supported player's own `DEVELOPING.md` (the Y2's is [devices/y2/DEVELOPING.md](devices/y2/DEVELOPING.md)) covers reaching that player and installing builds on it by hand.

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
