# MobileScreen design

Share the PC screen to the phone and the phone screen to the PC. Built like
MobileMic: a Rust + egui app in `app/`, a Kotlin app in `apk/`.

The owner asked for no questions, so the choices below were made without them.

## Choices
- **Wi-Fi (TCP), not Bluetooth.** RFCOMM is too slow for video.
- **JPEG frames, not H.264.** No codec setup on three platforms and nothing to
  drift or buffer. It costs bandwidth; H.264 is the next step if Wi-Fi is too slow.
- **Linux capture:** desktop portal plus a `gst-launch-1.0` child process.
  Linking GStreamer or PipeWire would add build dependencies.
- **Windows capture:** `xcap`, primary monitor.
- **Trust:** Accept on the PC for every connection. No encryption.
- **Latency:** only the newest frame is kept, at most two are unanswered.

## Not included
Sound, remote control, choosing a monitor on Windows, iOS.

The wire format is described at the top of `app/src/protocol.rs`.
