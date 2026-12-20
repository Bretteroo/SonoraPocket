# Installation

The Innioasis Y2 ships with Android 4.4, which was released in October of **2013**.  Ancient.

To install Sonora Pocket, we wipe out Android entirely and replace it with a Linux distribution from the excellent [Y2Linux project](https://github.com/SchulzCode/Y2Linux).  Y2Linux's own bundled _local_ music player, Reborn, is disabled and replaced with Sonora, because there's not really any other way to do it right now.

Reborn remains on the device in an inactive state, primarily because there's no supported way to switch between the two apps.

# Installing Sonora Pocket on an Innioasis Y2

Installing Sonora Pocket will erase your device entirely and will dedicate it to the purpose of controlling your Sonos system.  It will cease to be a local music player until you restore its factory firmware (or any of several alternate firmwares).

You don't need an SD card to install or use Sonora Pocket.  Sonora doesn't use external storage, so there's no benefit to having one in the device.  One less thing to buy!

Installation requires a Windows or Linux computer and a USB data cable.

## 1. Download three things

- The latest version of Sonora Pocket: `sonora-pocket-y2-VERSION.zip`, for example `sonora-pocket-y2-0.0.2.zip`
  - https://github.com/Bretteroo/SonoraPocket/releases
    - The release also has a file named `sonora-pocket-y2-update-VERSION.zip`. Your player downloads that one by itself once Sonora Pocket is installed, so you don't need it.

- The Innioasis Y2 firmware `y2_v3.2.0_FM-20260813`
  - https://www.innioasis.com/pages/support-details?type=y-2
    - This holds the Wi-Fi and Bluetooth firmware, which Sonora Pocket can't include.

- SP Flash Tool version `5.2032` (Windows or Linux only)
  - https://spflashtools.com/
    - MediaTek does not distribute SP Flash Tool publicly - this is an unofficial third-party site.

Unzip all three to separate folders.

## 2. Back up your player

Do this before anything else touches the player, and keep the file for as long as you own it.

Every Y2 holds a small amount of data that is its own: its Wi-Fi and Bluetooth addresses and the radio calibration measured at the factory. No download contains it. Installing Sonora Pocket never writes to it, but a slip in SP Flash Tool can, and a copy made now is the only way to put it back. The same file also holds the whole factory system as your player has it today.

The backup is about 1.8 GB. It does not include music or other files stored on the player; copy those to your computer the usual way first if you want them.

1. Turn the Y2 **off**.
2. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_Android_scatter.txt` from the **Innioasis firmware folder**. This only tells the tool what kind of player it is talking to. **Do not click Download.**
3. Switch to the **Readback** tab and click **Add**. A row appears.
4. Double-click the row, choose where to save the file, and name it something like `y2-backup.bin`.
5. In the box that opens, set **Region** to `EMMC_USER`, **Start Address** to `0x0` and **Length** to `0x72380000`, then click OK.
6. Click **Read Back**, then plug in the player.
7. A progress bar shows the copy. When a green check appears, unplug the player.
8. Check that the file is 1,916,272,640 bytes, then copy it somewhere safe that is not this computer.

Reading back changes nothing on the player. If the tool reports an error, stop here and do not go on to the next step until you have a backup of the right size.

Putting this file back is a repair job, not an everyday step, and the right way depends on what went wrong. If you ever need it, [open an issue](https://github.com/Bretteroo/SonoraPocket/issues) and say what happened before writing anything to the player.

## 3. Put Sonora Pocket on the player

1. Turn the Y2 **off**.
2. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_Android_scatter.txt` from the **Sonora Pocket folder**.
3. Ensure the dropdown menu is set to "Download Only", and that the four rows have their checkboxes checked.
4. Click Download, then plug in the player.
5. Progress bars will begin to appear showing you the status of the transfer.  When a green check appears, unplug the player and press its power button.

## 4. Enable Wi-Fi

1. Plug the player into the computer again. It'll show up as a drive.
2. Copy `system.img` from the **Innioasis firmware folder** into the player's `Firmware` folder.
3. Wait a few seconds. If all goes as planned, the file will disappear and the Firmware folder along with it.  That means the file has been successfully integrated and Wi-Fi is now enabled on your device.

You're done!

## Congratulations!

The installation process is now complete and you can begin using Sonora Pocket immediately.

## Updates

### Updating OTA

Sonora Pocket will check GitHub weekly for new releases, or you can manually ask it to check from `Settings>Online Updates>Check for Updates`.  With your consent, it will then install updates over the air with no additional connection to a computer required. Your settings, Wi-Fi networks, and music stay where they are.

### Updating from a computer

Sonora Pocket updates itself, but never the Y2Linux underneath it. When a release comes with a newer Y2Linux, you can move your player to it from a computer without losing anything: your settings, Wi-Fi networks, and music stay where they are.

1. Download the latest `sonora-pocket-y2-VERSION.zip` from the [releases page](https://github.com/Bretteroo/SonoraPocket/releases) and unzip it. That's your **Sonora Pocket folder**.
2. Turn the Y2 **off**.
3. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_preserve_data_scatter.txt` from the **Sonora Pocket folder**.
4. Ensure the dropdown menu is set to "Download Only", and that only the BOOTIMG and ANDROID rows are checked.
5. Click Download, then plug in the player.
6. When a green check appears, unplug the player and press its power button.

Sonora Pocket starts as before, at the version it already had, and keeps updating itself over the air.

## Revert to Stock Innioasis Firmware

If you decide that Sonora Pocket is not for you, you can always restore it back to its factory firmware. This wipes the entire device and returns it to its factory state.

1. Turn the player **off**.
2. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_Android_scatter.txt` from the **Innioasis Y2 Firmware** folder.
3. Ensure the dropdown menu is set to "Download Only". Innioasis's scatter file checks many rows on its own: uncheck all of them, then check only these four:
   - BOOTIMG (`boot.img`)
   - RECOVERY (`recovery.img`)
   - ANDROID (`system.img`)
   - USRDATA (`userdata.img`)

   Never check PRELOADER, UBOOT, MBR, EBR1, EBR2, NVRAM, PROTECT_F, PROTECT_S, or SECCFG. They hold the player's boot code, the map of its storage, and its own radio calibration; writing them can leave the player unable to start or to be flashed again.
4. Click Download, then plug in the player.
5. Progress bars will begin to appear showing you the status of the transfer.  When a green check appears, unplug the player and press its power button.

You're done!

If stock isn't doing it for you, you've got [half a dozen other good options](https://innioasis.app/firmware.html?model=Y2) to choose from!
