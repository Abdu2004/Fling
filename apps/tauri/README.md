# Fling Tauri shell

Desktop shell around `fling-core` and the shared UI. It owns one node for the
window's lifetime, starts the HTTPS server and multicast discovery, and exposes
typed commands/events to `apps/ui`.

> **Verified:** builds and boots on Linux with a `.deb` bundle (debug).
> **Not verified:** Windows and macOS bundles, Android APK, real two-device
> transfers through this shell. See `docs/reports/stage-6-report.md`.

## Prerequisites

* Rust 1.77+ (workspace toolchain is newer)
* Node 20+
* Linux: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev
  libjavascriptcoregtk-4.1-dev libxdo-dev librsvg2-dev patchelf`

## Run

```bash
cd apps/ui && npm install      # once
cd ../tauri
npx --yes @tauri-apps/cli@^2 dev
```

`dev` runs Vite on `localhost:1420` and opens the native window. The UI selects
`TauriBridge` automatically when `__TAURI_INTERNALS__` exists; a plain browser
still uses the simulator.

## Build

```bash
cd apps/tauri
npx --yes @tauri-apps/cli@^2 build                  # release bundles
npx --yes @tauri-apps/cli@^2 build --debug --bundles deb
```

Artifacts land in `target/<profile>/bundle/`.

## Layout

```
src-tauri/
  src/main.rs        binary entry
  src/lib.rs         builder, managed state, command registration
  src/state.rs       node/orchestrator/server/settings/history state
  src/commands.rs    15 Tauri commands
  src/events.rs      NodeEvent/TransferEvent → fling://* webview events
  src/dto.rs         camelCase JSON mirroring apps/ui/src/types.ts
  capabilities/      window permissions (core:default only)
  icons/             bundled 32/64/128/256 PNG + .ico
  tauri.conf.json    window, CSP, bundle metadata
```

## Commands

| Command | Purpose |
| --- | --- |
| `bootstrap` | device, settings, connection, history, devices |
| `discover` | announce and return nearby devices |
| `start_receiving` / `stop_receiving` | QR descriptor + connection state |
| `send` | files/folders by path to a discovered peer |
| `pick_files` / `pick_folder` | native dialogs returning paths, names and sizes |
| `list_roots` / `list_directory` / `list_media` | metadata-only filesystem browsing |
| `open_path` | hand a file/folder to the system viewer |
| `pause_transfer` / `resume_transfer` / `cancel_transfer` | session control |
| `respond_to_request` | accept/decline an incoming request |
| `history` / `clear_history` | SQLite-backed metadata |
| `get_settings` / `save_settings` | validated JSON settings |
| `plan_sync` / `start_sync` | folder scan/plan, send to a peer |

`tests/shell_transfer.rs` runs two full shell instances in one process and
sends 1 MiB over real TLS (ephemeral ports, auto-accept).

Events: `fling://devices`, `fling://connection`, `fling://incoming`,
`fling://incoming-accepted`, `fling://incoming-resolved`,
`fling://receive-progress`, `fling://transfer-event`, `fling://history`,
`fling://error`.

## Known gaps

* Device name changes need a restart (node config is immutable while running).
* Sync uses the local folder's name as a fixed remote destination
  (`<data_dir>/sync/<name>`); there is no remote-folder picker, scheduler or
  delete propagation.
* The core enforces QR join tokens when configured and `send` accepts an
  optional `joinToken`, but the app cannot set a token or scan a QR code yet.
* Android/Windows native bundles and hotspot plugins are not built here.
