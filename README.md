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
<img src="https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white&style=flat-square" alt="Rust: 2024 edition">
<img src="https://img.shields.io/badge/OpenGL%20ES-2.0-5586A4?logo=opengl&logoColor=white&style=flat-square" alt="OpenGL ES 2.0">
<img src="https://img.shields.io/badge/Python-3.13-3776AB?logo=python&logoColor=white&style=flat-square" alt="Python 3.13 on the player">
</p>

<p align="center">
<a href="https://ko-fi.com/bretteroo"><img src="https://img.shields.io/badge/-Support%20Sonora%20Pocket-13C3FF?style=flat-square&labelColor=555555&logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0iI2ZmZmZmZiIgZD0iTTEyIDIxcy03LjQtNC41LTkuNC05LjFDMS4xIDguMyAzLjMgNC42IDcgNC42YzIgMCAzLjYgMS4xIDUgMi45IDEuNC0xLjggMy0yLjkgNS0yLjkgMy43IDAgNS45IDMuNyA0LjQgNy4zQzE5LjQgMTYuNSAxMiAyMSAxMiAyMXoiLz48L3N2Zz4=" alt="Support Sonora Pocket"></a>
</p>

<p align="center">
  <a href="https://sonoracontroller.com/pocket/">Website</a> ·
  <a href="#-installation">Installing</a> ·
  <a href="https://github.com/Bretteroo/SonoraPocket/releases">Releases</a> ·
  <a href="https://github.com/Bretteroo/Sonora">Sonora for the web</a>
</p>

<img src="docs/images/y2-logo.webp" alt="An Innioasis Y2 starting Sonora Pocket, its logo on the screen" width="250" align="right">

<b>Sonora Pocket</b> is free software that takes inexpensive handheld audio players from companies you've never heard of and turns them into dedicated hardware controllers for Sonos devices.

It is the spiritual successor to Sonos' own CR100 (EOL 2009) and CR200 (EOL 2012) controllers.  Those were both official Sonos products.  This is not.

Sonora Pocket is a child project of <b>[Sonora](https://github.com/Bretteroo/Sonora)</b>, the free, self-hosted app that brings Sonos S1 and S2 device control to anything with a web browser.  Sonora Pocket is also free; you'll just have to buy a device to run it on.  Right now only one is supported, but more are planned.

Sonora Pocket runs on the player itself, so it needs no Sonora server running on your network.  Turn the player on, join your Wi-Fi, and your Sonos rooms are there!

It runs on these players:

- Innioasis Y2 ($50-60 on Amazon) [ [affiliate link](https://www.amazon.com/s?k=Innioasis+Y2&tag=sonora301-20)\* | [non-affiliate link](https://www.amazon.com/s?k=Innioasis+Y2) ]
- Absolutely nothing else.  Yet!

A human designed Sonora Pocket and Claude Code built it.

Sonora Pocket is not affiliated with Sonos, Inc.

<sub>\*As an Amazon Associate I earn from qualifying purchases. The second link goes to the same place - I just get nothin'.</sub>

<br clear="right">

## 🎵 What is it?

Sonora Pocket is a self-contained hardware port of <a href="https://sonoracontroller.com/">Sonora</a>.  It uses CR300, the virtual handheld device that ships with Sonora as a theme, adapted for the smaller screen of a non-virtual handheld device:

<p align="center">
  <img src="docs/images/cr300-to-y2-shoreline-animated.webp" alt="Sonora's CR300 and an Innioasis Y2 running Sonora Pocket, with an arrow from one to the other; both show the same song and cover on Now Playing" width="900">
</p>

### 🎨 Styles

Sonora Pocket includes 200 visual 'styles'. Some gently animated, some still.

<p align="center">
  <img src="docs/images/y2-style-poolside.webp" alt="A blue player in Poolside, turning through the rooms on the home screen" width="135">
  <img src="docs/images/y2-style-city-lights.webp" alt="A black player in City Lights, on Now Playing" width="135">
  <img src="docs/images/y2-style-shoreline.webp" alt="A yellow player in Shoreline, on Now Playing with its menu open" width="135">
  <img src="docs/images/y2-style-midnight-silk.webp" alt="A pink player in Midnight Silk, on Now Playing" width="135">
  <img src="docs/images/y2-style-lava-lamp.webp" alt="A red player in Lava Lamp, scrolling through Music" width="135">
  <img src="docs/images/y2-style-dragon-skin.webp" alt="A pale teal player in Dragon Skin, showing lyrics" width="135">
</p>

## 🚀 Installation

Installation methods vary per device.  Get started with [INSTALL.md](INSTALL.md).

### Updates

Once installed, Sonora Pocket can either update itself over Wi-Fi, or via a PC with a little help from you.

### Usage statistics

A while after setup, Sonora Pocket asks once whether it may count your player. If you say yes, it sends a short report right away and then once a week, with facts such as the player's model, the version, the style, the language, which features were used, how much battery the screen takes, and whether the app crashed. The server works out the country, adds each fact to a total, and doesn't keep the report. If you say no, nothing is sent. You can read exactly what's sent, and change your answer, in Settings under Controller Settings, Advanced Settings, Usage Statistics.

The program that does the counting is part of this project. [collector/README.md](collector/README.md) says what it keeps and what it doesn't.

## 🔮 Future Devices

Pull requests that add support for additional hardware devices are welcome. [docs/DEVELOPING.md](docs/DEVELOPING.md) explains how you or your robot can build that support.

Pull requests are only for adding a new device. If you've found a bug, an [issue report](https://github.com/Bretteroo/SonoraPocket/issues/new/choose) is preferred. Ideas for how Sonora Pocket works go in [Discussions](https://github.com/Bretteroo/SonoraPocket/discussions); [CONTRIBUTING.md](CONTRIBUTING.md) says more.

For a new device to be accepted into the project, it must:
- **Contain Wi-Fi hardware**.

  Even if the device's stock firmware may not use Wi-Fi, there's a good chance Sonora Pocket can.

- **Have physical controls**.

  Having a touchscreen doesn't disqualify a device outright, but the user should be able to control the app completely from whatever knobs, buttons, or keys the device has without resorting to tapping a screen.  I'm going for a certain vibe here, you know?

It's hard to find many devices that tick both of those boxes.

## 💙 Contributions

Issue reports are welcome!  Please only submit Pull Requests if you're submitting support for a new device or if I've asked you to do so.

## 👏🏻 Credits

> “I love that people are experimenting enough to build third-party solutions when we haven’t shipped something ourselves yet.”<br/>- Sonos CEO Tom Conrad, <a href="https://www.reddit.com/r/sonos/comments/1qofc3w/comment/o29qixo/">Jan 28, 2026</a>

- A big thanks goes to the [Y2linux project](https://github.com/SchulzCode/Y2Linux).  The work that its developer has done to not only dissect the Innioasis Y2, but also to provide an open platform for others to use has been incredibly helpful.  Sonora Pocket could not exist in its current form without it.

- The [rockslop](https://rockslop.jayd.ml/) project brings vibecoded ports of Rockbox to cheap hardware.  I've never even used Rockbox before, but rockslop just seemed like such a cool idea that it gave _me_ the idea to port Sonora to handheld devices.

## 🔒 License

<img src="docs/images/pocket-icon.webp" alt="" align="left" width="128"> This project is licensed under AGPL-3.0-only: the GNU Affero General Public License, version 3, and no later version. The full text is in [LICENSE](LICENSE).

Sonora Pocket is not affiliated with, endorsed by, or supported by Sonos Inc., Innioasis, or the Y2Linux project.  "Sonos" is a trademark of Sonos, Inc.

 
