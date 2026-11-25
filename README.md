# Fling

Fast, private, offline file sharing between Windows and Android. No accounts,
no servers, no ads, no tracking — devices talk directly.

> **Status: early.** The protocol/transfer core (Stages 1–4), the shared React
> UI (Stage 5) and a Linux desktop shell with a debug `.deb` (Stage 6) are
> implemented. Windows/Android packaging, native hotspot verification and real
> two-device testing through the shell are not done. See `docs/reports/` for
> what is verified and what is not.

## What works today

- LocalSend **protocol v2.2** core in Rust:
  - multicast discovery (224.0.0.167:53317) and `register`
  - `prepare-upload` with accept/decline for unknown devices
  - streaming `upload` with size limits, SHA-256 verification, path sanitization
  - `cancel`, `info`
- Self-signed TLS identity; **certificate fingerprint** is the device identity,
  pinned by senders
- Typed events for a future UI: device found, upload requested, progress,
  file received, session finished
- Shared React UI for Windows and Android: home, send, receive (QR), live
  transfers, history, folder sync and settings
- Tauri 2 desktop shell running the real core: discovery, transfers, incoming
  requests, history and settings, with a Linux debug installer
- CLI harness for two-machine testing

## Quick start (core)

```bash
./scripts/setup.sh                 # installs Rust, checks the toolchain
cargo test --all-targets
cargo clippy --all-targets -- -D warnings

# terminal 1 — receiver
cargo run -p fling-core --example cli -- serve --alias MyPC --auto-accept

# terminal 2 — find devices and send
cargo run -p fling-core --example cli -- discover
cargo run -p fling-core --example cli -- send \
  --ip 192.168.1.20 --fingerprint <peer-fp> ./some-file.zip
```

Received files land in `.fling-<port>/downloads/<session-id>/`.

## Quick start (UI)

```bash
cd apps/ui
npm install
npm run dev        # http://localhost:1420
npm test           # 17 Vitest/Testing Library tests
npm run build      # typecheck + production bundle
```

In a browser the UI uses an in-memory bridge that simulates discovery, hotspot
joining, transfers and incoming requests. Inside Tauri it automatically uses
the real core. File bytes never cross the JS boundary either way.

## Desktop (Tauri)

Linux prerequisites: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev
libjavascriptcoregtk-4.1-dev libxdo-dev librsvg2-dev patchelf`.

```bash
cd apps/ui && npm install
cd ../tauri
npx --yes @tauri-apps/cli@^2 dev
npx --yes @tauri-apps/cli@^2 build --debug --bundles deb
```

App data (identity, settings, history) lives in the platform app-data folder.
Windows and Android bundles are not built yet.

## Repository layout

```
core/                 Rust workspace crate (protocol, discovery, transfer)
apps/ui/              shared React UI (built; real bridge inside Tauri)
apps/tauri/           Tauri desktop shell + packaging (built and booted)
plugins/              Android (Kotlin) and Windows native pieces (not built yet)
assets/logo/          source logo
assets/generated/     generated icons (Windows ico, Android mipmaps, favicons)
design/brand.json     palette and tokens
docs/                 architecture, decisions, references, stage reports
scripts/              setup.sh, gen-assets.py
```

## Security model

- TLS 1.2/1.3 with a per-device self-signed certificate.
- Peers are identified by the SHA-256 fingerprint of that certificate.
- Unknown devices must be accepted; a decline is final (HTTP 403).
- Incoming filenames are sanitized to basenames; no path traversal.
- Declared sizes and checksums are enforced; bad data is deleted.
- Keys are stored with `0600` permissions; no telemetry or external calls.

## Documentation

- `docs/architecture.md` — diagrams and data flow
- `docs/decisions.md` — stack choices and risks
- `docs/references.md` — protocol and crates, with licenses
- `docs/reports/stage-0-report.md` … `stage-6-report.md` — evidence and gaps

## License

MIT — see `LICENSE`. Privacy statement: `PRIVACY.md`.
