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
