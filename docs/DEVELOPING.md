# Working on Sonora Pocket

For owners, each player's `INSTALL.md` is the whole install. This page is for working on the app: building it, making releases, and how updates reach players. What is particular to a player (reaching it, installing builds by hand, what to look at when something goes wrong) is in its own `DEVELOPING.md`; the Y2's is [devices/y2/DEVELOPING.md](../devices/y2/DEVELOPING.md).

It needs a Linux computer on x86-64 with `git`, `curl`, `node` 18 or newer, `python3` with `pip`, `openssl` 3, `tar`, `unzip` and `xxd`.

## Building

```
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
git clone https://github.com/Bretteroo/SonoraPocket
git clone https://github.com/Bretteroo/Sonora
cd SonoraPocket
scripts/fetch-sonora.sh ../Sonora
cargo test
cargo run -p sonora-sim
```

`cargo test` and `cargo run` cover the shared crates and the simulator, which need no player. For a player, add its Rust target and its cross toolchain and libraries, as its `device.env` describes. For the Y2:

```
rustup target add armv7-unknown-linux-gnueabihf
devices/y2/scripts/setup-host.sh # fetches the toolchain, copies libraries from a player; prints two export lines to run
scripts/build-device.sh y2
```

The program is `target/<the player's Rust target>/release/sonora-pocket`, and Doom is `target/doom/<player>/sonora-doom`.

## Releases

Players install over-the-air updates only if they are signed by the key their app was built with, so a build of your own needs a key of your own:

```
mkdir -p ~/.config/sonora-pocket
(umask 077; openssl genpkey -algorithm ed25519 -out ~/.config/sonora-pocket/release-key.pem)
openssl pkey -in ~/.config/sonora-pocket/release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64 > update/release-key.pub
```

Keep the `.pem` file private and backed up. Then, for each player:

```
scripts/build-release.sh y2
```

`dist/` then holds that player's update: `manifest-y2.json`, the app archive `sonora-pocket-y2-app-VERSION.tar.gz` (with `app/BACKEND`, a fingerprint of the backend's files, so a new build that leaves the backend alone keeps the one already running), and the runtime archive (Python and the backend's packages for the player's CPU). Building one player's release leaves the others' in `dist/` alone, so one published release carries every player's files. A player may add more after its release is built; the Y2 adds its owners' package (see its `DEVELOPING.md`).

## Updates

Settings, Online Updates installs a newer release over Wi-Fi. Each player reads its own manifest, `manifest-<id>.json`, from the latest published release, and refuses one that names another player. An update is installed only if its manifest is signed by the release key and each download matches it. The manifest also carries the number of the contract with the player's system that the version was written against (the `api` line of the player's `PLATFORM` file, or 0 for a player without one), and a player whose system has another number is not offered it. It may also name a system release to bundle (`system`: its name, sequence, manifest address and the manifest's SHA-256, from the player's `SYSTEM-UPDATE` file), signed with the rest; a player offers that on its Updates page once the version that names it runs, if its own system is older, and installs it only when the owner chooses (`SystemUpdater` in `runtime/src/device.rs`).

The version before stays on the player, and if the new one fails to start three times, the player goes back to it. To use another update address, put the address of a manifest in `update-url` in the app's folder on the player.
