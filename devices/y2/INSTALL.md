# Installing Sonora Pocket on an Innioasis Y2

This erases the player. Copy any music you want to keep to your computer first.

You need a Windows or Linux computer, the Y2's USB cable, and a 2.4 GHz Wi-Fi network (the one your Sonos speakers are on).

## 1. Download three things

- Sonora Pocket: `Sonora-Pocket-Y2-….zip` from https://github.com/Bretteroo/SonoraPocket/releases
- SP Flash Tool v5.2032, the program that writes it to the player.
- The Innioasis Y2 firmware v3.2.0: `rom_y2.zip` from https://github.com/y1-community/y1-stock-rom/releases/tag/3.2.0-fm (only this version works).

Unzip all three.

## 2. Put Sonora Pocket on the player

1. Switch the player off.
2. Open SP Flash Tool. On the Download tab, choose `MT6582_Android_scatter.txt` from the Sonora Pocket folder. Leave the list of boxes as it is, and leave the menu above it on "Download Only".
3. Click Download, then plug in the player.
4. When a green tick appears (about a minute), unplug the player and press its power button.

The first start takes a minute or two. Then Sonora Pocket appears.

## 3. Turn on Wi-Fi

1. Plug the player into the computer again. It shows up like a USB stick.
2. Copy `system.img` from the Innioasis firmware folder into the player's `Firmware` folder.
3. Wait a few seconds. On the player, pick your Wi-Fi network and enter its password.

Sonora Pocket finds your speakers within a minute. Done.

## Updates

Once a week Sonora Pocket looks on its GitHub page for a new release. When it finds one, it asks whether to install it: choose Update, or Not Now to keep the version you have. To look at any time, open Settings, then Online Updates, then Check for Updates. An update replaces Sonora Pocket only. The player's system and its own music app are left as they are.

### System updates

Now and then a Sonora Pocket release also brings an update for the player's system (Y2Linux). Sonora Pocket installs its own part first, as any update. After it restarts, Online Updates shows a System Update row. Choosing it explains what happens; choose Update to go ahead, or Not Now to keep the system you have. Sonora Pocket never installs a system update by itself.

The player needs its charger, or at least half its battery. It downloads the update, restarts and installs it, which takes a few minutes. Your music, settings, Wi-Fi and Sonora Pocket are all kept. You do not need to copy `system.img` again.

When it is done the player starts its own music app in place of Sonora Pocket. To bring Sonora Pocket back:

1. Download the restore package named in the release notes, `Sonora-Pocket-Y2-restore-….zip`, from https://github.com/Bretteroo/SonoraPocket/releases, and unzip it.
2. Switch the player off.
3. Open SP Flash Tool. On the Download tab, choose `MT6582_preserve_data_scatter.txt` from the restore folder. Exactly two boxes are ticked, BOOTIMG and ANDROID. Leave it that way, and leave the menu above it on "Download Only".
4. Click Download, then plug in the player. When the green tick appears, unplug it and press its power button.

Sonora Pocket starts again with everything as you left it. The restore package erases nothing.
