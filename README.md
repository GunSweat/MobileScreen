# MobileScreen

Show your PC screen on your Android phone, or your phone screen on your PC, on
Linux or Windows. The sister app of [MobileMic](https://github.com/GunSweat/MobileMic).

It works over your local network (Wi-Fi), not Bluetooth, which is too slow for video.

## Phone
Install `MobileScreen.apk` (Android 10 or newer).

## Linux
Needs a desktop with screen sharing support (KDE, GNOME and others) and
GStreamer with its PipeWire and JPEG plugins:

- Arch: `gst-plugin-pipewire gst-plugins-base gst-plugins-good`
- Debian, Ubuntu: `gstreamer1.0-tools gstreamer1.0-pipewire gstreamer1.0-plugins-base gstreamer1.0-plugins-good`

```sh
chmod +x MobileScreen-linux-x86_64
./MobileScreen-linux-x86_64
```

If you use a firewall, open port 47600, for example `sudo ufw allow 47600`.

## Windows
Run `MobileScreen-windows-x86_64.exe`. It is unsigned, so SmartScreen may ask
(More info, Run anyway). Allow it on private networks when the firewall asks.
Only the main monitor is shown, without the mouse pointer.

## Connect
Start the PC app and open MobileScreen on the phone. It finds your PC by itself;
if not, type the address shown in the PC window. Then tap one of:

- **See PC screen here**, then press **Accept** on the PC. Linux then asks which
  screen or window to share. Press Back on the phone to stop.
- **Share this screen to PC**, allow it on the phone (choose "Entire screen" to
  show everything), then press **Accept** on the PC.

Without Wi-Fi you can use a USB cable with USB debugging: run
`adb reverse tcp:47600 tcp:47600` and use the address `127.0.0.1`.

## Safety
Every connection needs your **Accept** on the PC. The picture is **not
encrypted**, so use it only on networks you trust. There is no sound and no
remote control.

## Build
- Desktop: `cd app && cargo build --release`
- APK: `cd apk && ./gradlew assembleDebug`

To test a Linux debug build without sharing a real screen, set
`MOBILESCREEN_TEST_SOURCE=1`. `MOBILESCREEN_ACCEPT=1` accepts every phone and
works in debug builds only.
