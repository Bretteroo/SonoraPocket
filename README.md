# Sonora for the Innioasis Y2

A native Sonos controller for the Innioasis Y2 music player. It is a second client of [Sonora](https://github.com/Bretteroo/Sonora), the web-based Sonos controller, and it runs Sonora's backend on the player itself, so it needs no server at home.

It runs on [Y2Linux](https://github.com/SchulzCode/Y2Linux) in place of that system's own music player.

## What it does

- Rooms: every room or group with what it is playing. Pause all.
- Now Playing: cover, title, progress, play modes, and the volume on the wheel.
- Queue: jump to a track, remove one, clear it.
- Music: Sonos favorites, Sonos playlists, the music library, saved radio, the music services in use, line-in. Play now, play next, add to the queue, or replace it.
- Grouping, a sleep timer, shuffle, repeat and crossfade, mute, and switching alarms on and off.
- All 48 of Sonora's CR300 styles, dark and light, their backdrops drawn again for this screen. City Lights moves; the other 23 styles in motion stand still for now. Twenty languages taken from Sonora, a time zone, brightness and a display sleep timer.
- Signal bars in the status line, and a status screen for the connection (address, channel, signal) behind the network's own row.
- Wi-Fi: a screen to choose a network and type its password on the wheel, shown by itself whenever the player has no connection.
- It sleeps with the player and finds the speakers again on waking.
- Reborn, Y2Linux's own player, stays installed: a Settings row switches to it, and holding both volume keys for three seconds switches back.
- Updates over Wi-Fi, signed, with a fallback to the version before.

Not there yet: hidden Wi-Fi networks, the ring home screen, motion for 23 of the styles, scripts that need text shaping (Arabic, Hebrew, the Indic scripts).

## Installing

[INSTALL.md](INSTALL.md) takes a stock Y2 to Sonora in three steps. [docs/DEVELOPING.md](docs/DEVELOPING.md) covers SSH to the player, building, and installing builds by hand.

## What is here

- `ui/`: the interface as a Rust library. It turns input, time and backend events into requests and a list of things to draw, and does no I/O. Its strings are extracted from Sonora's translation files when it is built.
- `client/`: carries those requests to a Sonora backend over HTTP and brings its events back over a WebSocket. Decodes cover art.
- `update/`: fetches, checks and installs signed releases.
- `device/`: the program that runs on the player. OpenGL ES 2.0 through DRM, the wheel and keys from evdev, and the duties Y2Linux gives its foreground app (sleep, shutdown, health).
- `sim/`: the same interface in a desktop window.
- `scripts/`: building a release and putting it on a player.

## The simulator

Most work needs no player. With a Rust toolchain (https://rustup.rs) and a Sonora checkout:

```
scripts/fetch-sonora.sh /path/to/Sonora
cargo run -p sonora-sim
```

That shows a made-up household and sends nothing anywhere. Up and Down turn the wheel, Enter selects (with Shift: held), Escape goes back (with Shift: held), Space is play/pause, Left and Right are previous and next, + and - are the volume keys, Q quits.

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

Sonora is not affiliated with or endorsed by Sonos, Innioasis, or the Y2Linux project.
