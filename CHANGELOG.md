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

### Not yet
- Parallel chunked transfers, resume, multi-recipient (Stage 2).
- Hotspot/QR/Wi-Fi join, media indexing, folder sync, UI, apps, installers.
