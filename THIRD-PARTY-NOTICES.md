# Third-party notices

Sonora Pocket is licensed under AGPL-3.0-only. It includes or links the components below, each under its own license.

## Fonts

Roboto Flex. Copyright 2017 The Roboto Flex Project Authors (https://github.com/TypeNetwork/Roboto-Flex). SIL Open Font License 1.1. The file is `ui/assets/fonts/RobotoFlex-Variable.ttf`, unmodified apart from its file name, and the license text is beside it in `RobotoFlex-OFL.txt`.

Noto Sans Arabic, Hebrew, Devanagari, Bengali, Gurmukhi, Gujarati, Oriya, Tamil, Telugu, Kannada, Malayalam, and Sinhala, the regular weight of each, for the scripts Roboto Flex lacks and that need shaping. Copyright The Noto Project Authors (https://github.com/notofonts/). SIL Open Font License 1.1. The files are `ui/assets/fonts/NotoSans*-Regular.ttf`, unmodified, as published in https://github.com/notofonts/notofonts.github.io (commit 9e4a4c7, `fonts/NotoSans*/hinted/ttf/`), and the license text is beside them in `Noto-OFL.txt`.

## Rust crates

Direct dependencies. Their own dependencies are recorded in `Cargo.lock`.

| Crate | Used by | License |
|---|---|---|
| ab_glyph | ui | Apache-2.0 |
| qrcodegen | ui (the code a phone reads to sign in to a service) | MIT |
| rustybuzz | ui (shaping Arabic, Hebrew and the Indic scripts) | MIT |
| unicode-bidi | ui (the order of right-to-left text) | MIT OR Apache-2.0 |
| unicode-general-category | ui | Apache-2.0 |
| serde, serde_json | ui, client, runtime, devices | MIT OR Apache-2.0 |
| ureq | client, update, runtime | MIT OR Apache-2.0 |
| ring | update | Apache-2.0 AND ISC |
| tungstenite | client | MIT OR Apache-2.0 |
| image | client, and ui's build script | MIT OR Apache-2.0 |
| zune-jpeg | ui | MIT OR Apache-2.0 OR Zlib |
| resvg | client (music services' logos), and ui's build script | Apache-2.0 OR MIT |
| libc | client, runtime, devices | MIT OR Apache-2.0 |
| png | sim, runtime | MIT OR Apache-2.0 |
| symphonia | runtime (decoding what the player plays itself) | MPL-2.0 |
| winit | sim | Apache-2.0 |
| softbuffer | sim | MIT OR Apache-2.0 |

Everything else in `Cargo.lock` is under MIT, Apache-2.0, BSD, ISC, Zlib, or Unicode-3.0 terms (the last for the ICU data that URL parsing pulls in), except `webpki-roots`, Mozilla's list of certificate authorities, which is under CDLA-Permissive-2.0, and Symphonia's own crates (`symphonia-*`), which are under MPL-2.0 like Symphonia. `cargo metadata` lists each one.

A release carries the license text and copyright notices of every crate built into the player's program, and of the fonts, in `THIRD-PARTY-LICENSES.txt` (written by `scripts/make-licenses.py` from the crates' published sources), beside this file in the app's folder on the player and at the top of the owners' package.

Symphonia is used unchanged, at the version `Cargo.lock` names. Its source, under MPL-2.0, is at https://github.com/pdeljanov/Symphonia and on crates.io.

## Tables

The names of the audio formats a soundbar reports on its TV input are looked up by the code the speaker gives (`tv_format` in `ui/src/app.rs`, with the `tvFormat.*` strings from Sonora). The codes are those of `AUDIO_INPUT_FORMATS` in [SoCo](https://github.com/SoCo/SoCo) (master, 18effdc), as Sonora carries them; SoCo is under the MIT license, Copyright (c) Rahim Sonawalla and individual contributors.

## The Y2's boot splash

`devices/y2/splash/splash.c` is Y2Linux's boot splash (`tools/graphics/reborn-splash.c` in https://github.com/SchulzCode/Y2Linux, commit 133fb2e), changed to show Sonora Pocket's load screen. It is under the MIT license, Copyright (c) 2026 Y2Linux contributors, whose text is beside it in `LICENSE-Y2Linux`, and the changes to it are under the same license. The milestone names and their places on the bar in `devices/y2/splash/src/main.rs` are Y2Linux's.

## On the player

The player binary links the system's libdrm, libgbm, libEGL, and libGLESv2 (Mesa and libdrm, MIT) at run time and ships none of them. Where the system image has Noto fonts (SIL Open Font License 1.1), it reads them for scripts Roboto Flex lacks; they are not part of this repository.

## In a release

The runtime archive of a release holds CPython 3.13 from python-build-standalone (https://github.com/astral-sh/python-build-standalone; Python Software Foundation License, with the licenses of the libraries built into it under `python/lib/python3.13/`), and the Python packages pinned in each player's `devices/<id>/requirements.txt`, each with its own license file under `site/`. The packages with compiled parts are the builds published on PyPI or, for httptools, uvloop, and PyYAML, on piwheels (https://www.piwheels.org). The Y2's runtime also holds Pillow 13.0.0 (https://python-pillow.org; MIT-CMU license), built from its published source by `scripts/build-pillow.sh` with only JPEG and PNG support, and with two libraries linked into it: libjpeg-turbo 3.2.1 (https://libjpeg-turbo.org; the IJG license and the Modified (3-clause) BSD License, and parts under the zlib License) and zlib 1.4 (https://zlib.net; zlib License). Their license texts are under `site/PIL/licenses/`, and Pillow's own under `site/pillow-13.0.0.dist-info/`. The release build also compiles the backend and these packages to Python bytecode with the same CPython for the build computer, which is not shipped.

## Doom

`doom/` is a separate program, `sonora-doom`, under the GNU General Public License, version 2 or (at your option) any later version (`doom/LICENSE`). It is [doomgeneric](https://github.com/ozkl/doomgeneric) by ozkl, derived from Chocolate Doom (Simon Howard) and Doom (id Software), unchanged in `doom/engine/`, with a platform layer for Sonora Pocket in `doom/sonora/`. Sonora Pocket starts it and exchanges only a picture, keys, and sound with it; it shares no code with Sonora Pocket. Each release carries the program with its complete source in `doom/`. No part of the game's data is included: the shareware `DOOM1.WAD` is downloaded by the backend on the player when the owner agrees, from the Internet Archive.

## In the owners' package

`sonora-pocket-y2-VERSION.zip`, the owners' package for the Innioasis Y2, is Y2Linux's first-install release (https://github.com/SchulzCode/Y2Linux) with Sonora Pocket added to two of its images. Y2Linux's files carry their own SPDX license identifiers: the Linux kernel and its drivers are GPL-2.0, the Buildroot packages are under their own licenses, and Reborn is MIT. The package's `SOURCES.txt` names the Y2Linux release and commit it was made from; that release publishes the corresponding sources of every package in the images (Buildroot legal-info, the third-party and toolchain source archives, and the Linux archive) at https://github.com/SchulzCode/Y2Linux/releases, in the release of the version `SOURCES.txt` names. No MediaTek radio firmware is in the package.

## The collector

The program that adds up usage statistics (`collector/`) looks countries up in a file it makes from the [IP to Country Lite](https://db-ip.com/db/download/ip-to-country-lite) database by DB-IP, which is under the [Creative Commons Attribution 4.0 International License](https://creativecommons.org/licenses/by/4.0/). It downloads the database where it runs; no part of it is in this repository or in a release, and nothing of it goes on a player. The page that shows the totals links to DB-IP, as the license asks. The names of the countries in `collector/src/country-names.php` are from `iso3166.tab` in the IANA time zone database, which is in the public domain.

## Sonora

The backend and the translations come from Sonora (https://github.com/Bretteroo/Sonora, AGPL-3.0-only, same copyright holder), from the commit a release names in its `SONORA_PIN` file. The interface's strings are extracted from its i18n files when `ui` is built. The screen styles are read out of its CR300 theme the same way (`scripts/make-styles.mjs`), and their backdrops, three photographs among them (Dune, Linen, and the garden behind Rain on Glass), are drawn again for this screen. The three photographs are the copyright holder's own, made with AI tools. So is the cover the FM radio plays under (`ui/assets/fm-radio.webp`).

Three of the moving styles draw from maps in shades of gray, which Sonora made from the work of others and which are shipped here at half size:

- Low Orbit and Earthrise: [NASA imagery](https://science.nasa.gov/earth/earth-observatory/earth-at-night/maps/), public domain. Low Orbit's lights, land, seas, and clouds are the Earth Observatory's Black Marble 2016, [Blue Marble: Next Generation](https://science.nasa.gov/earth/earth-observatory/blue-marble-next-generation/) (October 2004), and the clouds of the [Blue Marble](https://science.nasa.gov/earth/earth-observatory/the-blue-marble-true-color-global-imagery-at-1km-resolution/) of 2002, both by Reto Stockli (NASA Goddard Space Flight Center). Earthrise's earth and moon are the Scientific Visualization Studio's [3615](https://svs.gsfc.nasa.gov/3615/), the earth with clouds, by Greg Shirah (the Blue Marble data is courtesy of Reto Stockli, NASA/GSFC), and [4720](https://svs.gsfc.nasa.gov/4720/), the CGI Moon Kit, by Ernie Wright (from the camera and the laser altimeter of the Lunar Reconnaissance Orbiter; NASA/GSFC/Arizona State University). NASA has not endorsed Sonora or Sonora Pocket.
- Terra Incognita: made with [Natural Earth](https://www.naturalearthdata.com/), public domain, its woods from the NASA imagery above. The names on it are set in [IM Fell English](https://fonts.google.com/specimen/IM+Fell+English) by Igino Marini (OFL-1.1); the font itself is not shipped.
