<p align="center">
  <img src="docs/images/sonora-pocket-logo.png" alt="Sonora Pocket" width="620">
</p>

<p align="center">
  <b>A controller for Sonos devices that fits in your pocket.</b><br><br>
  <b>Sonora Pocket</b> is free software that runs on inexpensive handheld hardware.<br>It's based on <a href="https://github.com/Bretteroo/Sonora">Sonora</a>, the free project that brings Sonos S1 and S2 device control to any device with a web browser.
</p>

<p align="center">
<a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--only-1e5aa8?style=flat-square" alt="license: AGPL-3.0-only"></a>
<img src="https://img.shields.io/badge/Sonos-S1%20%7C%20S2-000000?logo=sonos&logoColor=white&style=flat-square" alt="Sonos: S1 and S2">
<img src="https://img.shields.io/badge/OS-Y2Linux-444444?logo=linux&logoColor=white&style=flat-square" alt="OS: Y2Linux">
<img src="https://img.shields.io/badge/Rust-2021-b7410e?logo=rust&logoColor=white&style=flat-square" alt="Rust: 2021 edition">
<img src="https://img.shields.io/badge/OpenGL%20ES-2.0-5586A4?logo=opengl&logoColor=white&style=flat-square" alt="OpenGL ES 2.0">
<img src="https://img.shields.io/badge/Python-3.13-3776AB?logo=python&logoColor=white&style=flat-square" alt="Python 3.13 on the player">
</p>

<p align="center">
<a href="https://ko-fi.com/bretteroo"><img src="https://img.shields.io/badge/-Support%20Sonora%20Pocket-13C3FF?style=flat-square&labelColor=555555&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0iI2ZmZmZmZiIgZD0iTTEyIDIxcy03LjQtNC41LTkuNC05LjFDMS4xIDguMyAzLjMgNC42IDcgNC42YzIgMCAzLjYgMS4xIDUgMi45IDEuNC0xLjggMy0yLjkgNS0yLjkgMy43IDAgNS45IDMuNyA0LjQgNy4zQzE5LjQgMTYuNSAxMiAyMSAxMiAyMXoiLz48L3N2Zz4=" alt="Support Sonora Pocket"></a>
</p>

<p align="center">
  <a href="https://sonoracontroller.com/pocket/">Website</a> ·
  <a href="devices/y2/INSTALL.md">Install on a Y2</a> ·
  <a href="https://github.com/Bretteroo/SonoraPocket/releases">Releases</a> ·
  <a href="https://github.com/Bretteroo/Sonora">Sonora for the web</a>
</p>

<img src="docs/images/y2-logo.webp" alt="An Innioasis Y2 starting Sonora Pocket, its logo on the screen" width="250" align="right">

Sonora Pocket is a native controller for Sonos devices, made for pocket music players. It's a portable version of [Sonora](https://github.com/Bretteroo/Sonora), the web-based controller for Sonos devices.  It runs on the player itself, so it needs no Sonora server running on your network.  Turn the player on, join your Wi-Fi, and your Sonos rooms are there!

It runs on these players:

- Innioasis Y2 <a href="https://link.amazon/B04i6WSdO">Buy on Amazon (affiliate link)</a>
- Literally nothing else.  Yet!

Pull requests that add support for any other players are welcome. [docs/DEVELOPING.md](docs/DEVELOPING.md) explains how to build support for additional devices.

Please don't submit support for touchscreen-only devices.  At that point, why wouldn't you just use a phone app?  That's what Sonora and Sonora Pocket are trying to get _away_ from.

<br clear="right">

## What it does

Sonora Pocket is a port of CR300, the virtual handheld device that ships with Sonora as a theme, meant to be the spiritual successor to Sonos' own CR100 and CR200.

<p align="center">
  <img src="docs/images/cr300-to-y2.webp" alt="Sonora's CR300 and an Innioasis Y2 running Sonora Pocket, with an arrow from one to the other; both show the same song and cover on Now Playing" width="900">
</p>

<table align="center">
  <tr>
    <td><img src="docs/images/cr300-to-y2-cr300.webp" alt="Sonora's CR300 showing Now Playing" width="593"></td>
    <td><img src="docs/images/cr300-to-y2-arrow.webp" alt="An arrow pointing right" width="102"></td>
    <td><img src="docs/images/cr300-to-y2-y2.webp" alt="An Innioasis Y2 running Sonora Pocket, showing the same song on Now Playing" width="205"></td>
  </tr>
  <tr>
    <td align="center">CR300 in Sonora, running on a browser on your PC or phone</td>
    <td></td>
    <td align="center">Sonora Pocket, running in your hand</td>
  </tr>
</table>

Sonora Pocket does just about everything that Sonora does.

Sonora Pocket also includes all 48 of CR300's "styles", visual backdrops for the screen.

<p align="center">
  <img src="docs/images/y2-now-playing.webp" alt="Now Playing on a black player: a cover, the song's title and artist, and a progress bar" height="330">
  &nbsp;&nbsp;
  <img src="docs/images/y2-menu.webp" alt="A room's menu in the Northern Lights style on a teal player: Volume, Mute, Shuffle, Repeat, Crossfade, and Alarms & Timers" height="330">
  &nbsp;&nbsp;
  <img src="docs/images/y2-output.webp" alt="The Output page on a silver player: Headphone Jack, Speaker, and Bluetooth headphones" height="330">
</p>

## Styles

All 48 of CR300's styles, drawn again for a 480x360 screen. Twenty-four of them move.

<p align="center">
  <img src="docs/images/y2-styles.webp" alt="Six players, in purple, yellow, red, blue, pink, and light yellow, showing the same rooms in six styles: City Lights, Dune, Long Play, Northern Lights, Paper White, and Poolside" width="900">
</p>

## Installing

Each player has its own installation instructions:

- [Innioasis Y2](devices/y2/INSTALL.md)
- More TBA...

## Updates

Once installed via USB, updating Sonora Pocket is all handled on the device itself over Wi-Fi.

## Developing

To bring Sonora Pocket to a player it doesn't run on yet, see [docs/DEVELOPING.md](docs/DEVELOPING.md).

## License

AGPL-3.0-only. See `LICENSE`. Third-party components are listed in `THIRD-PARTY-NOTICES.md`.

Sonora Pocket is not affiliated with or endorsed by Sonos, Innioasis, or the Y2Linux project.
