# Changelog

## [Unreleased]
### Fixed
- Client-to-hotspot-host transfers no longer fail: the HTTPS server always
  binds `0.0.0.0` (one listener for Wi-Fi, hotspot and mobile data), the QR
  carries the access point's own address rather than a stale Wi-Fi IP, and the
  scanner prefers the gateway of the hotspot it actually joined before falling
  back to the QR host, the Android hotspot gateways, and one routing retry.
- A peer that cannot be reached after scanning now reports "Devices are not on
  the same network. Please connect to the same Wi-Fi or Hotspot." instead of a
  raw socket error; a wrong-device TLS fingerprint and an expired join token
  keep their own actionable messages.
- QR scanning is no longer blocked by the current network state: the camera
  opens immediately and a failed connection is explained afterwards, because
  the code itself carries the receiver's hotspot credentials. A code that
  carries hotspot credentials now pauses on a Connect/Cancel prompt naming the
  hotspot, and Connect invokes the explicit `connect_to_hotspot(ssid, pass)`
  command, which resolves once the Kotlin `WifiNetworkSpecifier` callback has
  bound the process to the receiver's access point.
- The receive listener is verified to serve senders concurrently: a regression
  test holds two unknown devices' upload requests open at once and accepts
  both, which a sequential accept loop could not do.
- Android 12+ prerequisites are checked before receiving. When location
  services are off, or a hotspot is in the way while joining, Fling opens the
  matching system panel (`ACTION_WIFI`, `ACTION_INTERNET_CONNECTIVITY`,
  `ACTION_LOCATION_SOURCE_SETTINGS`) because the app cannot change those states
  itself.
- Selected files in the send sheet render as a thumbnail grid with the file
  size and type underneath, including image previews from the system picker's
  cached copies (the asset scope now includes `$APPCACHE`).
- Transfers now give Xender-style feedback: a short vibration on completion, a
  triple pattern on failure, a screen wake lock while a transfer is running,
  and transfer speed with estimated time remaining.
- The file browser now shows real image and video thumbnails on Android: the
  asset protocol scope includes public shared storage and the app data folder,
  videos render a muted first frame in their tile, and Photos/Videos open as a
  thumbnail grid instead of a list of names.
- Received files are now visible to the user: on Android they are written to
  public `Download/Fling/` (`Images`, `Videos`, `Audio`, `Documents`) instead of
  the private app sandbox, in-flight bytes stay in a hidden staging folder, and
  the Files screen lists the new public folder alongside app storage.
- Android's MediaStore is told about each received file through
  `MediaScannerConnection.scanFile`, so photos and videos appear in the gallery
  without a reboot (respects the existing "Save to gallery" setting).
- The scanner now releases the camera as soon as a code decodes, including when
  it pauses for a hotspot prompt, instead of holding it through the TLS
  handshake.
- Scanning a hotspot QR code no longer tries to connect over the current
  network: the scanner explains that the receiver is on its own Wi-Fi and joins
  the advertised SSID on confirmation, then connects.
- Android release APKs no longer lose the bundled ML Kit barcode model: the
  `gen/android` project is tracked, `scripts/patch-android.sh` re-applies the
  dependency/signing/permission edits idempotently and fails the build when
  `com.google.mlkit:barcode-scanning` is not in the release classpath, and an
  Android CI job asserts the model and the embedded UI are inside the APK.
- Phones on the same Wi-Fi can now receive discovery announcements: the app
  holds a `WifiManager.MulticastLock` while foregrounded, broadcasts to each
  interface's netmask-derived directed address as well as `255.255.255.255`,
  replies to fresh announcements with a unicast reply, and surfaces
  bind/announce errors instead of failing silently.
- QR scanning requests camera permission before opening the camera, shows
  denied/failed states with a Settings deep link and a retry, and holds the
  camera only while scanning.
- The receiving phone now shows a completed transfer: receive progress is
  matched by the sender's file id (it previously used a made-up id and never
  matched), and `receive-complete`, `receive-cancelled` and `receive-failed`
  events update the row instead of leaving it at 0% forever. SHA-256 failures
  are reported to the receiver as well as to the sender, with byte and hash
  logs on the upload path.
- Scanning a QR code navigates to the send sheet immediately instead of after a
  400 ms JavaScript timer, so Android timer throttling can no longer leave the
  sheet stuck on "Connecting…" after the native connect succeeded. Scanner
  state transitions are logged to logcat.
- Browse files works on Android: storage roots no longer depend on `HOME`
  (which Android does not set), the received-files folder is listed explicitly,
  media/storage read permissions are declared and requested once, and a failed
  root listing shows the error with a retry instead of a blank screen.

### Added
- Hotspot Mode: the Receive screen can create an Android local-only hotspot
  (`LocalOnlyHotspot`), advertises its SSID/password/IP in the existing signed
  QR payload, and releases the reservation on stop. The sender joins with
  `WifiNetworkSpecifier`, binds the app process to that network so the core can
  reach `192.168.43.1` while mobile data is up, and unbinds when the transfer
  finishes. Shared Wi-Fi remains the fallback when Android refuses.
- Kotlin `FlingConnectionPlugin` (`startHotspot`, `stopHotspot`, `joinNetwork`,
  `leaveNetwork`, `scanMediaFile`) is compiled into the Android app and driven
  from Rust through Tauri's mobile plugin handle; `scripts/patch-android.sh`
  restores those sources and permissions after an Android project regeneration.
- Xender-style scanner UI: windowed camera behind a dark scrim with a cutout,
  corner brackets, a sweeping scan line, Scan / My code tabs, and a
  `idle → scanning → decoded → connecting → connected | error` state machine
  with Vitest coverage.
- Panic hook and `android_logger` so Rust panics reach `adb logcat -s Fling:V`.
- Settings → Debug panel showing discovery sockets, interfaces, broadcast
  targets and packet counters.

## [0.1.0] - 2026-11-25
### Added
- LocalSend protocol v2.2 core: multicast discovery, register, prepare-upload,
  upload, cancel, info.
- Self-signed TLS identity with SHA-256 certificate fingerprints and pinning.
- Accept/decline flow for unknown devices, trusted-device bypass.
- Streaming uploads with size limits, checksum verification, filename
  sanitization, and session caps.
- Fling fast-mode capability advertisement in device info.
- CLI harness (`serve`, `discover`, `send`) and a 35-test suite.
- Brand palette and generated Windows/Android/web icons from the supplied logo.
- Fast mode: chunked parallel transfers with per-peer connection pooling,
  resume manifests on both sides, pause/resume/cancel and multi-recipient
  sessions.
- QR connection descriptors (`fling://connect/…`) with integrity tags and
  fingerprint pinning, plus the hotspot/same-Wi-Fi connection state machine.
- Folder sync planning (ignore rules, Skip/Overwrite/Rename conflicts, metered
  gate), SQLite transfer history and atomic JSON settings.
- Android Kotlin scaffolds (hotspot, Wi-Fi join, MediaStore, share sheet,
  foreground service) and a Windows tethering/firewall crate — reviewed but
  **not compiled** (no SDKs on the build host).

- Shared React 19 + TypeScript UI (Stage 5): design tokens, 18 reusable
  components, home/send/receive/transfers/history/sync/settings screens, QR
  panel, incoming-request approval, light/dark themes and a typed bridge with
  an in-memory simulator.

- Adaptive UI and a Files explorer: phone tabs/full-screen picker, tablet
  rail, desktop sidebar/DnD/shortcuts, storage browsing, previews, shared
  selection tray and metadata-only native listings.
- Tauri 2 desktop shell (Stage 6): 21 commands and 9 events over the real
  core, persisted settings/history, incoming-request approval, and a Linux
  debug `.deb` that boots under Xvfb.
- `NodeEvent::UploadAccepted` so the shell can tie an accepted request to its
  transferring session.
- Native file/folder dialogs in the desktop shell, plus a two-instance
  integration test that transfers 1 MiB over real TLS through `send_paths`.
- GitHub Actions workflow for Rust, UI and the Linux bundle (not yet run).
- QR join-token enforcement: upload routes require `x-fling-join-token` when a
  token is configured, and the client/orchestrator sends it.
- Folder sync against a real remote index: the receiver exposes a token-gated
  listing, fast-mode sync lands in `<data_dir>/sync/<folder name>`, and the Sync
  screen selects a peer, scans and starts.

### Not yet
- Windows/macOS/Android packaging and signing; release (non-debug) installers.
- A UI path that sets or scans join tokens.
- Storybook, Playwright and a browser-based visual pass.
- Compiled/verified native hotspot code; real-device and LocalSend interop tests.
