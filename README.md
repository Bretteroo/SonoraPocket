<p align="center">
  <img src="docs/images/sonora-pocket-logo.png" alt="Sonora Pocket" width="620">
</p>

<p align="center">
  <b>A dedicated handheld hardware controller for Sonos devices.</b>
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
  <a href="#Installing">Installing</a> ·
  <a href="https://github.com/Bretteroo/SonoraPocket/releases">Releases</a> ·
  <a href="https://github.com/Bretteroo/Sonora">Sonora for the web</a>
</p>

<img src="docs/images/y2-logo.webp" alt="An Innioasis Y2 starting Sonora Pocket, its logo on the screen" width="250" align="right">

<b>Sonora Pocket</b> is free software that takes inexpensive handheld audio players from companies you've never heard of and turns them into dedicated hardware controllers for Sonos devices.

It is the spiritual successor to Sonos' own CR100 (EOL 2009) and CR200 (EOL 2012) controllers.  Those were both official Sonos products.  This is not.

Sonora Pocket is a child project of <b>[Sonora](https://github.com/Bretteroo/Sonora)</b>, the free, self-hosted project that brings Sonos S1 and S2 device control to any device with a web browser.  Sonora Pocket is also free; you'll just need to buy the hardware.  Right now only one device is supported, but more are planned.

Sonora Pocket runs on the player itself, so it needs no Sonora server running on your network.  Turn the player on, join your Wi-Fi, and your Sonos rooms are there!

It runs on these players:

- Innioasis Y2
- Absolutely nothing else.  Yet!

A human designed Sonora Pocket and Claude Code built it.

Sonora Pocket is not affiliated with Sonos, Inc.
<br clear="right">

## What it does

Sonora Pocket is a port of CR300, the virtual handheld device that ships with Sonora as a theme.

Sonora Pocket takes the CR300 interface and puts it on a real hardware device.  (You can always run CR300 from your phone's browser in Sonora proper if buttons aren't your thing.)

<p align="center">
  <img src="docs/images/cr300-to-y2.webp" alt="Sonora's CR300 and an Innioasis Y2 running Sonora Pocket, with an arrow from one to the other; both show the same song and cover on Now Playing" width="900">
</p>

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

## Future Devices

Pull requests that add support for additional hardware devices are welcome. [docs/DEVELOPING.md](docs/DEVELOPING.md) explains how to build that support.

For a new device to be accepted into the project, it must:
- **Have physical controls**.

  A touchscreen doesn't disqualify a device outright, but the user should be able to control the app completely from whatever knobs, buttons, or keys the device has without resorting to tapping a screen.  I'm going for a certain vibe here.

- **Contain Wi-Fi hardware**.

  Even if the device's stock firmware may not use it, there's a good chance Sonora Pocket can.

It's hard to find many devices that tick both of those boxes.

## 👏🏻 Credits

> “I love that people are experimenting enough to build third-party solutions when we haven’t shipped something ourselves yet.”<br/>- Sonos CEO Tom Conrad, <a href="https://www.reddit.com/r/sonos/comments/1qofc3w/comment/o29qixo/">Jan 28, 2026</a>

- A big thanks goes to the [Y2linux project](https://github.com/SchulzCode/Y2Linux).  The work that its developer has done to not only dissect the Innioasis Y2, but also to provide an open platform for others to use has been incredibly helpful.  Sonora Pocket could not exist in its current form without it.
  
- <b>Sources of Inspiration:</b>
  - <a href="https://github.com/svrooij/sonos-api-docs">Unofficial Sonos docs</a>
  - <a href="https://github.com/svrooij/sonos-net">sonos-net</a>
  - <a href="https://github.com/SoCo/SoCo">SoCo</a>
  - <a href="https://github.com/BookCatKid/SoCo-music-services-and-more/tree/music-services">SoCo music-services fork</a>
  - <a href="https://github.com/svrooij/node-sonos-ts">node-sonos-ts</a>


## License

AGPL-3.0-only. See `LICENSE`. Third-party components are listed in `THIRD-PARTY-NOTICES.md`.

Sonora Pocket is not affiliated with or endorsed by Sonos, Innioasis, or the Y2Linux project.
