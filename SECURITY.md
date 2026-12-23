# Security

## Your speakers

Sonora Pocket controls your speakers the way Sonora does: directly, over your home network, with no Sonos account and no cloud service in between. Sonora's backend runs on the player, and its controls listen only on the player itself, so nothing else on your network can use them. One other port (50206) is open to your network, because your speakers send word of their changes to it. It takes no commands, but it doesn't check who is talking: something on your network could send it false news, and the player's screen would show it until the next update from the speakers.

Like Sonos' own apps, Sonora Pocket has no login. Anyone holding the player can control your speakers, the same as anyone holding a phone with the Sonos app.

## Updates

Sonora Pocket updates itself from this repository's releases on GitHub, over HTTPS. Every release is signed, and a player installs an update only when its signature matches the key the player's copy of Sonora Pocket was built with, and each file it downloads matches what the signed list says. The version before stays on the player, and if a new one fails to start three times, the player goes back to it.

Updates bring only Sonora Pocket. The system under it (Y2Linux, on a Y2) changes only when you flash a new package from a computer.

## The player

On a Y2, the system is [Y2Linux](https://github.com/SchulzCode/Y2Linux). It allows SSH only with a key built into the player's data image, and the package you install from has none, so a player installed from it can't be reached over SSH. Y2Linux keeps your Wi-Fi networks and their passwords on the player.

## Lyrics

Lyrics come from [LRCLIB](https://lrclib.net), a free, community-run library, and only after you agree to it on the player. The player then sends LRCLIB each song's title, artist, album, and length, and LRCLIB sees your IP address. Nothing else is sent.

## Reporting a vulnerability

Use GitHub's private reporting: open the repository's **Security** tab and choose **Report a vulnerability**, or go straight to <https://github.com/Bretteroo/SonoraPocket/security/advisories/new>. Your report will be hidden from public view.

Please don't report a security problem in a public issue. Thanks for reporting!
