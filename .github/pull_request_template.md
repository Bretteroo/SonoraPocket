<!--
Thanks for wanting to help with Sonora Pocket.

Pull requests are accepted for two things only:

  1. Bringing Sonora Pocket to a new player.
  2. Fixing how it runs on a player it already supports.

Anything else, such as a bug in how Pocket behaves on every player or a change to how it works, please open as an issue instead:
https://github.com/Bretteroo/SonoraPocket/issues/new/choose

A pull request for anything else will be closed with a pointer to the issues. CONTRIBUTING.md says more.
-->

## What this is

- [ ] Support for a new player: <!-- name it -->
- [ ] A fix for a player already supported: <!-- name it, and link the issue if there is one -->

## What it changes

<!-- In a few sentences: what was wrong or missing on the player, and what this does about it. -->

## How it was tested on the player

<!-- Only what ran on the player itself. Mark anything checked only in the simulator as such. Photos or a short video of it running help, since the project may not have the player on hand. -->

## Checklist

- [ ] `cargo test` passes, and `scripts/build-device.sh` still builds every player already supported.
- [ ] Everything about the player is in its own folder, `devices/<id>/`, as [docs/DEVELOPING.md](https://github.com/Bretteroo/SonoraPocket/blob/main/docs/DEVELOPING.md) describes.
- [ ] For a new player: its `INSTALL.md` takes an owner from a stock player to Sonora Pocket with no SSH and no building, and the player is in the README's list and has a card in `INSTALL.md`.
- [ ] The work is mine to give, and I license it under AGPL-3.0-only, the same license as the rest of Sonora Pocket.
