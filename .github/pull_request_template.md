<!--
Thanks for wanting to help with Sonora Pocket.

Pull requests are only for adding support for a new device, unless you've been asked to open one.

Found a bug? An issue report is preferred over a pull request, even if you know the fix:
https://github.com/Bretteroo/SonoraPocket/issues/new/choose

An idea for how Sonora Pocket works? Bring it up in Discussions:
https://github.com/Bretteroo/SonoraPocket/discussions

A pull request for anything else will be closed with a pointer to the issues or Discussions. CONTRIBUTING.md says more.
-->

## The new device

<!-- Its maker and model, and a link to its new player issue. -->

## What works, and what doesn't yet

<!-- In a few sentences. -->

## How it was tested on the device

<!-- Only what ran on the device itself. Mark anything checked only in the simulator as such. Photos or a short video of it running help, since the project may not have one on hand. -->

## Checklist

- [ ] `cargo test` passes, and `scripts/build-device.sh` still builds every player already supported.
- [ ] Everything about the device is in its own folder, `devices/<id>/`, as [docs/DEVELOPING.md](https://github.com/Bretteroo/SonoraPocket/blob/main/docs/DEVELOPING.md) describes.
- [ ] Its `INSTALL.md` takes an owner from a stock device to Sonora Pocket with no SSH and no building, and the device is in the README's list and has a card in `INSTALL.md`.
- [ ] The work is mine to give, and I license it under AGPL-3.0-only, the same license as the rest of Sonora Pocket.
