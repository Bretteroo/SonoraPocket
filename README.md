<p align="center">
  <img src="docs/images/sonora-pocket-logo.png" alt="Sonora Pocket" width="620">
</p>

<p align="center">
  <b>A Sonos controller that fits in your pocket.</b><br><br>
  <b>Sonora Pocket</b> is free software that runs on inexpensive handheld hardware.<br>It's based on <a href="https://github.com/Bretteroo/Sonora">Sonora</a>, the free project that brings Sonos S1 and S2 device control to any device with a web browser.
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

Sonora Pocket is a native Sonos controller for pocket music players. It's a portable version of [Sonora](https://github.com/Bretteroo/Sonora), the web-based Sonos controller.  It runs on the player itself, so it needs no Sonora server at home.  Turn the player on, join your Wi-Fi, and your rooms are there.

It runs on these players:

- Innioasis Y2
- Literally nothing else.  Yet!

Pull requests that add support for any other players are welcome. [docs/DEVELOPING.md](docs/DEVELOPING.md) explains how to build support for additional devices.

Please don't submit support for touchscreen-only devices.  At that point, why wouldn't you just use a phone app?  That's what Sonora and Sonora Pocket are trying to get _away_ from.

<br clear="right">

## What it does

Sonora Pocket does just about everything that Sonora does.  It's a port of CR300, the virtual handheld device that ships with Sonora as a theme, meant to be the spiritual successor to Sonos' own CR100 and CR200.

Sonora Pocket also includes all 48 of CR300's "styles", visual backdrops for the screen.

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

## Updates

Once installed via USB, updating Sonora Pocket is all handled on the device itself over Wi-Fi.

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
