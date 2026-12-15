# Installing Sonora Pocket on an Innioasis Y2

This erases the player. Copy any music you want to keep to your computer first.

You need a Windows or Linux computer, the Y2's USB cable, and a 2.4 GHz Wi-Fi network (the one your Sonos speakers are on).

## 1. Download three things

- The latest version of Sonora Pocket: `Sonora-Pocket-Y2-….zip`
  - https://github.com/Bretteroo/SonoraPocket/releases

- The Innioasis Y2 firmware `y2_v3.2.0_FM-20260813`
  - https://www.innioasis.com/pages/support-details?type=y-2.
    - This holds the wifi firmware that only Innioasis is authorized to distribute.

- SP Flash Tool version `5.2032` (Windows or Linux only)
  - https://spflashtools.com/
    - MediaTek does not distribute SP Flash Tool publicly - this is an unofficial third-party site.

Unzip all three to separate folders.

## 2. Put Sonora Pocket on the player

1. Turn the player **off**.
2. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_Android_scatter.txt` from the **Sonora Pocket folder**.
3. Ensure the dropdown menu is set to "Download Only", and that the four rows have their checkboxes checked.
4. Click Download, then plug in the player.
5. Progress bars will begin to appear showing you the status of the transfer.  When a green check appears, unplug the player and press its power button.

You're done!

## 3. Turn on Wi-Fi

1. Plug the player into the computer again. It shows up like a USB stick.
2. Copy `system.img` from the **Innioasis firmware folder** into the player's `Firmware` folder.
3. Wait a few seconds. If all goes as planned, the file will disappear and the Firmware folder along with it.  That means the file has been successfully integrated and Wifi is now enabled.
4. Sonora Pocket will present you with a wifi menu.  Connect to your wifi, and you're done!

## Updates

Once a week Sonora Pocket checks its GitHub page for a new release. When it finds one, it asks whether to install it: choose Update, or Not Now to keep the version you have. To look at any time, open Settings, then Online Updates, then Check for Updates. An update replaces Sonora Pocket only. The player's system and its own music app are left as they are.

## Revert to Stock Innioasis Firmware

If you decide that Sonora Pocket is not for you, you can always restore it to back to its factory firmware:

1. Turn the player **off**.
2. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_Android_scatter.txt` from the **Innioasis Y2 Firmware** folder.
3. Ensure the dropdown menu is set to "Download Only", and that the four rows have their checkboxes checked.
4. Click Download, then plug in the player.
5. Progress bars will begin to appear showing you the status of the transfer.  When a green check appears, unplug the player and press its power button.

You're done!

If stock isn't doing it for you, you've got <a href="https://innioasis.app/firmware.html?model=Y2">half a dozen other good options</a> to choose from!

### System updates

Now and then a Sonora Pocket release also brings an update for the player's system (Y2Linux). Sonora Pocket installs its own part first, as any update. After it restarts, Online Updates shows a System Update row. Choosing it explains what happens; choose Update to go ahead, or Not Now to keep the system you have. Sonora Pocket never installs a system update by itself.

The player needs its charger, or at least half its battery. It downloads the update, restarts and installs it, which takes a few minutes. Your music, settings, Wi-Fi and Sonora Pocket are all kept. You do not need to copy `system.img` again.

When it is done the player starts its own music app in place of Sonora Pocket. To bring Sonora Pocket back:

1. Download the restore package named in the release notes, `Sonora-Pocket-Y2-restore-….zip`, from https://github.com/Bretteroo/SonoraPocket/releases, and unzip it.
2. Switch the player off.
3. Open SP Flash Tool. On the Download tab, choose `MT6582_preserve_data_scatter.txt` from the restore folder. Exactly two boxes are ticked, BOOTIMG and ANDROID. Leave it that way, and leave the menu above it on "Download Only".
4. Click Download, then plug in the player. When the green tick appears, unplug it and press its power button.

Sonora Pocket starts again with everything as you left it. The restore package erases nothing.
