# Installation

The Innioasis Y2 ships with Android 4.4, which was released in October of **2013**.  Ancient.

To install Sonora Pocket, we wipe out Android entirely and replace it with a Linux distribution from the excellent [Y2Linux project](https://github.com/SchulzCode/Y2Linux).  Y2Linux's own bundled _local_ music player, Reborn, is disabled and replaced with Sonora, because there's not really any other way to do it right now.

Reborn remains on the device in an inactive state, primarily because there's no supported way to switch between the two apps.

# Installing Sonora Pocket on an Innioasis Y2

Installing Sonora Pocket will erase your device entirely and will dedicate it to the purpose of controlling your Sonos system.  It will cease to be a local music player until you restore its factory firmware (or any of several alternate firmwares).

You don't need an SD card to install or use Sonora Pocket.  Sonora doesn't use external storage, so there's no benefit to having one in the device.  One less thing to buy!

Installation requires only a USB data cable.  Proceed at your own risk.

## 1. Download two things

- Updater CE
  - https://innioasis.app/guide.html
    - This app for Linux, macOS, and Windows will download and install Sonora Pocket to your device.

- Innioasis' factory Y2 firmware: `y2_v3.2.0_FM-20260813`
  - https://www.innioasis.com/pages/support-details?type=y-2
    - This holds the Wi-Fi and Bluetooth firmware, which Sonora Pocket can't include.

## 2. Put Sonora Pocket on the player

Installing erases everything on the player, music included. Copy anything you want to keep to your computer first.

1. Launch Updater CE.
2. Select "Innioasis", "Y2", and "Sonora Pocket" from the dropdowns.  Select the latest available version.
3. Click Install.  The app will download Sonora Pocket and walk you through the installation process, step by step.
4. Unplug the Y2 from your computer.

## 3. Enable Wi-Fi

1. With the Y2 powered on, plug the player into the computer again. It'll show up as a drive.
   - If you're on macOS, you'll need to install and run [OpenMTP](https://github.com/ganeshrvel/openmtp/releases) to see (and interact with) that drive.
3. Copy `system.img` from the **Innioasis firmware folder** into the player's `Firmware` folder.
4. Wait a few seconds. Eventually the file will disappear (and the Firmware folder along with it,) and Sonora Pocket on your Y2 will become fully functional.

You're done!

## Congratulations!

The installation process is now complete and you can begin using Sonora Pocket immediately.



<details>
<summary><b>Windows & Linux Manual Installation</b></summary>
<br>

**NOTE:** You shouldn't ever have to do this.  Installation via Updater CE (above) is the preferred installation method.

## 1. Download three things

- The latest version of Sonora Pocket: `sonora-pocket-y2-VERSION.zip`, for example `sonora-pocket-y2-0.1.0.zip`
  - https://github.com/Bretteroo/SonoraPocket/releases
    - The release also has a file named `sonora-pocket-y2-update-VERSION.zip`. Your player downloads that one by itself once Sonora Pocket is installed, so you don't need it.

- The Innioasis Y2 firmware `y2_v3.2.0_FM-20260813`
  - https://www.innioasis.com/pages/support-details?type=y-2
    - This holds the Wi-Fi and Bluetooth firmware, which Sonora Pocket can't include.

- SP Flash Tool version `5.2032` (Windows or Linux only)
  - https://spflashtools.com/
    - MediaTek does not distribute SP Flash Tool publicly - this is an unofficial third-party site.

Unzip all three to separate folders.

## 2. Put Sonora Pocket on the player

Installing erases everything on the player, music included. Copy anything you want to keep to your computer first.

1. Turn the Y2 **off**.
2. Open SP Flash Tool. On the Download tab, for the **Scatter-loading File**, select `MT6582_Android_scatter.txt` from the **Sonora Pocket folder**.
3. Ensure the dropdown menu is set to "Download Only", and that the four rows have their checkboxes checked.
4. Click Download, then plug in the player.
5. Progress bars will begin to appear showing you the status of the transfer.  When a green check appears, unplug the player and press its power button.

## 3. Enable Wi-Fi

1. Plug the player into the computer again. It'll show up as a drive.
2. Copy `system.img` from the **Innioasis firmware folder** into the player's `Firmware` folder.
3. Wait a few seconds. Eventually the file will disappear and the Firmware folder along with it.  That means the file has been successfully integrated and Wi-Fi and Bluetooth are now enabled on your device.

You're done!

## Congratulations!

The installation process is now complete and you can begin using Sonora Pocket immediately.
</details>

<details>
<summary><b>macOS Manual Installation</b></summary>
<br>

**NOTE:** You shouldn't ever have to do this.  Installation via Updater CE (above) is the preferred installation method.

It's possible, but you'll have to ask your robot how to install manually from macOS.  Sorry, but I don't have a Mac to test this on.
</details>

## Updates

### Updating OTA

Sonora Pocket will check GitHub weekly for new releases, or you can check at any time by opening `Settings>Online Updates`.

With your consent, it will then install updates over the air with no additional connection to a computer required. Your settings, Wi-Fi networks, and music will stay where they are.

Sonora Pocket updates itself, but it can't update the Y2Linux OS underneath it.  For most releases this is fine.  Future release notes will indicate if an update from a computer is required.

After the update you'll be on the latest version of Sonora Pocket running on the version of Y2Linux that was installed the last time you flashed it from a computer.

### Updating from a computer

Sonora Pocket updates itself over the air, but not the Y2Linux OS underneath it.  Doing so would wipe out some Sonora Pocket settings that only a flash from a computer could restore.  To update both Sonora Pocket and its OS, you'll (currently) need to do so from a computer. Your settings, Wi-Fi networks, and music will stay where they are.

1. Launch [Updater CE](https://innioasis.app/guide.html) and open its Settings.  If your Y2 isn't listed there with Sonora Pocket on it, click Add Player and add it.  The app can only keep your settings if it knows what's on the player.
2. Select "Innioasis", "Y2", and "Sonora Pocket" from the dropdowns.  Select the latest available version.
3. Click Install.
4. When the app tells you to power off the Y2, make sure that "Keep my settings and media" is checked **before** you click Next.
   - If that checkbox isn't there, stop.  Going on would erase everything on the player.  Go back to step 1.
5. The app will walk you through the rest of the update, step by step.
6. Unplug the Y2 from your computer and press its power button.  If the app offers you a guide to finish the installation, you can skip it.  Your player's Wi-Fi is already set up.

You'll then be on the latest version of Sonora Pocket running atop the latest bundled version of Y2Linux.

## Revert to Stock Innioasis Firmware

If you decide that Sonora Pocket is not for you, you can always restore it back to its factory firmware. This wipes the entire device and returns it to its factory state.

1. Launch [Updater CE](https://innioasis.app/guide.html).
2. Select "Innioasis", "Y2", and "Original Software" from the dropdowns.  Select the latest available version.
3. Click Install.  The app will download the factory firmware and walk you through the installation process, step by step.
   - If the app offers to keep your settings and media, leave that unchecked so that the factory firmware starts fresh.
4. Unplug the Y2 from your computer and press its power button.

You're done!

If you weren't happy with Sonora, and the stock firmware isn't doing it for you, there are many good [alternatative firmware options](https://innioasis.app/firmware.html?model=Y2) to choose from!
