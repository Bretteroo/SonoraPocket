# Installing Sonora on an Innioasis Y2

This erases the player. Copy any music you want to keep to your computer first.

You need a Windows or Linux computer, the Y2's USB cable, and a 2.4 GHz Wi-Fi network (the one your Sonos speakers are on).

## 1. Download three things

- Sonora: `Sonora-Y2-….zip` from https://github.com/Bretteroo/sonora-y2/releases
- SP Flash Tool v5.2032, the program that writes it to the player.
- The Innioasis Y2 firmware v3.2.0: `rom_y2.zip` from https://github.com/y1-community/y1-stock-rom/releases/tag/3.2.0-fm (only this version works).

Unzip all three.

## 2. Put Sonora on the player

1. Switch the player off.
2. Open SP Flash Tool. On the Download tab, choose `MT6582_Android_scatter.txt` from the Sonora folder. Leave the list of boxes as it is, and leave the menu above it on "Download Only".
3. Click Download, then plug in the player.
4. When a green tick appears (about a minute), unplug the player and press its power button.

The first start takes a minute or two. Then Sonora appears.

## 3. Turn on Wi-Fi

1. Plug the player into the computer again. It shows up like a USB stick.
2. Copy `system.img` from the Innioasis firmware folder into the player's `Firmware` folder.
3. Wait a few seconds. On the player, pick your Wi-Fi network and enter its password.

Sonora finds your speakers within a minute. Done.
