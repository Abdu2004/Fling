# Android release 5: crash, discovery and scanner report

Date: 2026-12-01. Target: `v0.1.0-test.5` APK (`app.fling.desktop`, Android 7+,
arm64-v8a).

This report separates what was **proven in this repository** from what needs a
real phone. Nothing below is claimed as device-verified.

## Root causes

### A. Release APKs lost the ML Kit dependency (crash on scan)

`apps/tauri/src-tauri/gen/` was in `.gitignore`, so the whole Android project —
including the `com.google.mlkit:barcode-scanning` dependency, the debug-key
release signing config and any manifest permissions — existed only on the
machine that ran `android init`. A clean checkout or CI build regenerated the
project without them. Without that artifact the scanner classes are missing at
runtime (`NoClassDefFoundError`), which aborts the app on Android.

**Fix**

- `apps/tauri/src-tauri/gen/android` is now tracked (only `gen/schemas`,
  build dirs, `local.properties` and the copied `.so` stay ignored).
- `scripts/patch-android.sh` re-applies every required edit idempotently and
  fails the build if `com.google.mlkit:barcode-scanning` is not in
  `arm64ReleaseRuntimeClasspath`. It is called by
  `.github/workflows/android.yml`.
- `app/proguard-rules.pro` keeps ML Kit, Play-Services barcode and CameraX
  classes for R8.

### B. Android dropped incoming discovery packets (phones never found each other)

Sending a broadcast does not require a `WifiManager.MulticastLock`, receiving
one does: without the lock the Wi-Fi chip discards incoming broadcast and
multicast frames. The app had no lock, so a phone could announce but never hear
a peer.

**Fix**

- `MainActivity.kt` (tracked) acquires a non-reference-counted
  `MulticastLock` in `onResume` and releases it in `onPause`.
- `AndroidManifest.xml` declares `CHANGE_WIFI_MULTICAST_STATE` and
  `ACCESS_WIFI_STATE`.
- `core/src/discovery.rs` computes the directed broadcast from each
  interface's **netmask** (`192.168.1.42/255.255.255.0 → 192.168.1.255`)
  instead of assuming `/24`, and still sends to `255.255.255.255`.
- The receive loop answers a fresh announcement with a unicast `announce:
  false` reply (rate-limited to one per peer every 2 s), so the phone that opens
  second discovers the one already open.
- Bind failures on UDP 53317 are surfaced (log + `fling://error`) and shown in
  Settings → Debug instead of silently disabling discovery.
- Self-filtering still compares certificate fingerprints, not alias or IP.

### C. Scanning had no permission gate and no failure UI

`scanQr()` requested permission but threw a string error, which the send screen
turned into a toast that disappeared; there was no retry, no Settings deep link
and no release of the camera if the app was backgrounded mid-scan.

**Fix**

- `apps/ui/src/components/Scanner/`: a pure state machine
  (`idle → scanning → decoded → connecting → connected | error`) with Vitest
  coverage, a Xender-style overlay (scrim, ~72% cutout, corner brackets, sweeping
  line, Scan / My code tabs, close button) and a controller that
  releases the camera on background/close.
- The camera runs with `scan({ windowed: true })`, which mounts the preview
  behind a transparent webview so the overlay draws over the live feed.
- Bad QR codes are rejected client-side (`parseQrPayload`) with a toast and the
  camera keeps scanning; valid codes show "Connecting…", then "Connected!" and
  the send sheet.
- Connect is bounded to 10 s and failures show a retry/settings action instead
  of a dead frame.

## What was verified here (build-time evidence)

- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -p fling-core discovery`: 5 passed (netmask broadcast maths,
  round trip between two sockets).
- `npm run typecheck`: clean. `npx vitest run`: 38 passed, 13 of them for the
  scanner state machine and payload validation.
- `./scripts/patch-android.sh` exits 0 and prints
  `verified com.google.mlkit:barcode-scanning is in arm64ReleaseRuntimeClasspath`.
- Release APK `app-arm64-release.apk`, 19,041,463 bytes, sha256
  `32220606e4df2d5e32144c888dda31ba6d230b080a7b4e05d679b2432e068be3`:
  - `package: app.fling.desktop`, versionCode 1000, versionName 0.1.0
  - permissions: `INTERNET`, `CAMERA`, `ACCESS_WIFI_STATE`,
    `CHANGE_WIFI_MULTICAST_STATE`, `ACCESS_NETWORK_STATE`, `VIBRATE`
  - `native-code: 'arm64-v8a'`
  - `classes.dex` contains 726 `mlkit_vision_barcode` symbols (R8 did **not**
    strip the barcode model) and `app/fling/desktop/MainActivity` (so the
    MulticastLock code is in the APK)
  - `lib/arm64-v8a/libfling_desktop_lib.so` (10,302,904 bytes) embeds
    `assets/index-C079k6AU.js`, which is the built UI containing
    "Align the QR code inside the frame" — i.e. the scanner UI is in the APK
  - R8 mapping output exists for `arm64Release`, confirming a minified build

## Not verified (no Android device, emulator or adb in this environment)

- The original crash's `adb logcat`, and the fixed APK's permission prompt and
  successful scan on hardware.
- Two phones discovering each other, in both open orders, and a real transfer
  with a matching SHA-256. Broadcast reception needs a phone; the Raspberry-Pi
  and loopback tests only prove the maths and the socket wiring.
- Interop with a real LocalSend v2.2 client.
- The scanner overlay visually: the camera-in-the-webview layering (`windowed`)
  is device behaviour and was not seen rendering.
- Screen-lock/background camera release: implemented against
  `visibilitychange`, not observed on a phone.

To collect the missing evidence:

```bash
adb install -r fling-android-arm64-test.apk
adb logcat -s Fling:V RustStdout:V chromium:V   # panics now log here as tag Fling
```

## Known gaps

- No torch toggle: `tauri-plugin-barcode-scanner` does not expose the flash, and
  driving it needs a separate native torch plugin.
- "Enter IP manually" is not offered on connect failure: `connect_scanned`
  requires the QR's pinned fingerprint and join token, so an IP alone cannot
  authenticate a peer yet.
- The `fling://connect?ip=…` payload shape from one draft of this task does not
  exist; the core uses `fling://connect/<base64url(json)>.<tag>`, and the UI
  validates that shape.
