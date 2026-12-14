# Doom, for Sonora Pocket

This folder is a separate program from Sonora Pocket. It is licensed under the GNU General Public License, version 2 or (at your option) any later version; the license text is in `LICENSE`. Sonora Pocket itself is under a different license (AGPL-3.0-only) and shares no code with this program. Sonora Pocket starts it, shows the picture it draws, and sends it the player's keys; nothing else passes between the two.

## What is here

- `engine/` is [doomgeneric](https://github.com/ozkl/doomgeneric) by ozkl, a portable Doom engine derived from Chocolate Doom, unchanged, at commit `e257a09527062bfb986b6e5e0780839b6cbd5b71` (its source files and headers; the build files for other platforms are left out). Its source files carry the GNU GPL notice ("either version 2 of the License, or (at your option) any later version"), with copyright by id Software, Inc. and Simon Howard. `engine/LICENSE` and `engine/README.md` are its own.
- `sonora/` is the platform layer written for Sonora Pocket, under the same license, and the same on every player: `doomgeneric_sonora.c` (the picture into a shared file, keys from standard input, and its own `I_Quit`, which the `Makefile` puts in place of the engine's so that quitting ends the program), `i_sonorasound.c` (sound and music, mixed and written to standard output) and the `Makefile`. The top of `doomgeneric_sonora.c` describes the shared file and the messages.

The complete corresponding source of `sonora-doom` is this folder. Each Sonora Pocket release carries a copy of it beside the program.

## The game's data is not here

No part of the game itself is in this folder or anywhere in Sonora Pocket: no levels, graphics, sounds, or music. The engine needs the data file of Doom's shareware release, `DOOM1.WAD` (version 1.9). The first time Doom is opened, Sonora Pocket asks whether to download it. If the owner agrees, Sonora's backend on the player fetches it once from the Internet Archive, checks it against the file's known SHA-1 digest, and keeps it. That file belongs to its owners and is not covered by either license here.

## Building

`scripts/build-doom.sh DEVICE` cross-builds it for a player into `target/doom/DEVICE/`, with that player's compiler. `make -C doom/sonora CC=cc OUT=somewhere` builds it for the computer it runs on.
