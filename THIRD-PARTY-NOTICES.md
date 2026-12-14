# Third-party notices

Sonora for the Innioasis Y2 is licensed under AGPL-3.0-only. It includes or links the components below, each under its own license.

## Fonts

Roboto Flex. Copyright 2017 The Roboto Flex Project Authors (https://github.com/TypeNetwork/Roboto-Flex). SIL Open Font License 1.1. The file is `ui/assets/fonts/RobotoFlex-Variable.ttf`, unmodified apart from its file name, and the license text is beside it in `RobotoFlex-OFL.txt`.

## Rust crates

Direct dependencies. Their own dependencies are recorded in `Cargo.lock`.

| Crate | Used by | License |
|---|---|---|
| ab_glyph | ui | Apache-2.0 |
| serde, serde_json | ui, client, device | MIT OR Apache-2.0 |
| ureq | client, update | MIT OR Apache-2.0 |
| ring | update | Apache-2.0 AND ISC |
| tungstenite | client | MIT OR Apache-2.0 |
| image | client, and ui's build script | MIT OR Apache-2.0 |
| zune-jpeg | ui | MIT OR Apache-2.0 OR Zlib |
| resvg | ui's build script only; not in any binary | Apache-2.0 OR MIT |
| libc | client, device | MIT OR Apache-2.0 |
| png | sim, device | MIT OR Apache-2.0 |
| winit | sim | Apache-2.0 |
| softbuffer | sim | MIT OR Apache-2.0 |

Everything else in `Cargo.lock` is under MIT, Apache-2.0, BSD, ISC, Zlib, or Unicode-3.0 terms (the last for the ICU data that URL parsing pulls in), except `webpki-roots`, Mozilla's list of certificate authorities, which is under CDLA-Permissive-2.0. `cargo metadata` lists each one.

## On the player

The player binary links the system's libdrm, libgbm, libEGL and libGLESv2 (Mesa and libdrm, MIT) at run time and ships none of them. Where the system image has Noto fonts (SIL Open Font License 1.1), it reads them for scripts Roboto Flex lacks; they are not part of this repository.

## In a release

The runtime archive of a release holds CPython 3.13 from python-build-standalone (https://github.com/astral-sh/python-build-standalone; Python Software Foundation License, with the licenses of the libraries built into it under `python/lib/python3.13/`), and the Python packages pinned in `scripts/requirements-y2.txt`, each with its own license file under `site/`. The packages with compiled parts are the builds published on PyPI or, for httptools, uvloop and PyYAML, on piwheels (https://www.piwheels.org).

## In the owners' package

`Sonora-Y2-VERSION.zip` is Y2Linux's first-install release (https://github.com/SchulzCode/Y2Linux) with Sonora added to two of its images. Y2Linux's files carry their own SPDX license identifiers: the Linux kernel and its drivers are GPL-2.0, the Buildroot packages are under their own licenses, and Reborn is MIT. The package's `SOURCES.txt` names the Y2Linux release and commit it was made from; that release publishes the corresponding sources of every package in the images (Buildroot legal-info and the Linux archive), and a Sonora release that carries the package carries those source archives beside it. No MediaTek radio firmware is in the package.

## Sonora

The backend and the translations come from Sonora (https://github.com/Bretteroo/Sonora, AGPL-3.0-only, same copyright holder) at the tag in `SONORA_PIN`. The interface's strings are extracted from its i18n files when `ui` is built. The 48 screen styles are read out of its CR300 theme the same way (`scripts/make-styles.mjs`), and their backdrops, three photographs among them (Dune, Linen, and the garden behind Rain on Glass), are drawn again for this screen when `ui` is built.
