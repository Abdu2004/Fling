# Changelog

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

### Not yet
- Tauri shell, installers and CI release artifacts (Stage 6).
- Storybook, Playwright and a browser-based visual pass.
- Compiled/verified native hotspot code; real-device and LocalSend interop tests.
- Host-side enforcement of the QR join token.
